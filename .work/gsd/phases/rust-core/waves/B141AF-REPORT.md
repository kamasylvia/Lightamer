# B14-1aF 报告：蒙版坐标架修复（未裁剪归一化 + 装载器裁剪平移）

> 结论头：**修复完成**。蒙版坐标架已改为「未裁剪传感器架 + 装载器裁剪平移」；逐位对照架
> （16/16 逐字片段，含两段 rawprepare 变换）与合成接线门全绿，全套 **1500 / 0 / 57**，
> 静态门与 `Cargo.lock` 全绿。**22 MP 跨实现四硬门未跑**：内存线 55% 在本 lane 时段未达到
> （读数 47–52%，见 §8.1/§8.3，一次 57% 瞬态在起跑当场复核为 48% 后中止），按红线 9 如实
> 记录，命令与断言就位待补跑。

## 1 读数复核（2026-12-09，HEAD `1cb2690a`，release 二进制 `target/release/lightamer-cli`）

逐条复核塔台第 1 节，全部对上（行号以钉子 `0217b5f1d5` 实读为准）：

1. **上游管线输入 = 未裁剪整张 raw**：`src/imageio/imageio.c:1236-1237` 把 `buf.width/height`
   交给 `dt_dev_pixelpipe_set_input`；`pixelpipe_hb.c:397-407` 存成 `pipe->iwidth/iheight`。
   装载器 `imageio_rawspeed.cc:323-336`：`img->width/height = r->getUncroppedDim()`（未裁剪），
   `crop_x/crop_y = r->getCropOffset()`，`p_width/p_height = width - crop_x - crop_right`。
   管线缓冲是 mipmap FULL 的未裁剪图（同文件 445-460 `bufSize_mipmap = img->width*img->height`）。
2. **形状按未裁剪架归一化**：`masks/circle.c:1162-1168`
   （`wi=piece->pipe->iwidth`；`centerx=center[0]*wi`；`mindim=MIN(wi,hi)`；
   `radius2=r*mindim*r*mindim`；`total=(r+border)*mindim`）；`masks/gradient.c:1293-1301`
   （`wd=pipe->iwidth`、`ht=pipe->iheight`，`hwscale=1/hypot(wd,ht)`，offset 同式）。
3. **rawprepare 的裁剪平移**：`iop/rawprepare.c:208-231` `distort_transform` 逐点 `-=`
   `(left*scale, top*scale)`；`:233-256` `distort_backtransform` 逐点 `+=`；
   `scale = piece->buf_in.scale / piece->iscale`；`left/top == 0` 直接早退。`left/top` 缺省 =
   装载器裁剪（`:920-944 reload_defaults`）。rawprepare 带 `DISTORT` 旗。
4. **圆的外轮廓走 transform（减回）**：`circle.c:1229-1231` 对输入架外轮廓调
   `dt_dev_distort_transform_plus(..., DIR_BACK_INCL, ...)`；网格点走 backtransform
   （`:1305-1307`）；渐变网格点 `gradient.c:1278-1282` 同。`develop.c:3165-3189` 的 dispatch
   只调「序号 ≤ 本模块、已启用、带 transform」的模块——本批链上只有 rawprepare 命中。
5. **三张样张解码读数**（`lightamer-cli decode --dump`，实跑，与塔台表逐字一致）：

| 样张 | 有效区 | 未裁剪 | crop left/top/right/bottom | orientation |
|---|---|---|---|---|
| `5G4A9394-compressed-lossless.DNG` | 5760×3840 | **5920×3950** | **140 / 96** / 20 / 14 | 1 |
| `Panasonic_DC-S9_ISO200_3_2.RW2` | 6016×4016 | 6016×4016 | 0 / 0 / 0 / 0 | none |
| `7RM5-LosslessCompressedLarge.ARW` | 9568×6376 | **9728×6656** | 0 / 0 / 160 / 280 | 1 |

6. **预言数值**：DNG 上圆心 = (0.5·5920, 0.5·3950) − (140, 96) = **(2820, 1879)**，
   半径 = 0.25·3950 = **987.5**，外缘 total = 0.30·3950 = **1185**；我方现行 = (2880, 1920) /
   960 / 1152。塔台实测钉版圆 `(2820.45, 1879.9)`，与之吻合 = 根因确认。

**语义偏差（预检原文）**：B14 预检「链上没有几何模块时坐标变换就是恒等」对门用 DNG 不成立
——rawprepare 在链上且带非零裁剪（它的 `distort_backtransform` 加回 `(left, top)`）。
B14-1a 的恒等桩因此只对零裁剪样张成立。本批对照架改成调用两段逐字 rawprepare 片段。

## 2 设计（评审修订版）

### Q0 三件小事

1. `crates/lightamer-history/src/settings.rs` `canonical_json`：把合并的 `if` 拆成两支——
   `blend.opacity` 非有限 → `param: BLEND_OPACITY_KEY`；`blend.mask.has_non_finite()` →
   `param: "mask"`。`non_finite_mask_refuses_instead_of_mangling` 断言 `param == "mask"`。
2. `apps/lightamer-cli/tests/mask_gate.rs::mask_engine_export_matches_probe`：在它自己的
   `run_masked_variant` 之前 `export_prefs(before)`、之后 `export_prefs(after)` 并逐字节比对
   （与另两法同款）；文件头「每条渲染用例都带」从此为真。
3. 文档：`docs/PIPELINE.md` 成形蒙版段改成「未裁剪架 + 装载器裁剪平移」；`docs/ORACLE-BASELINE.md`
   追加「蒙版坐标架」一节（三组读数 + 两段新片段）；`crates/lightamer-oracle/README.md`、
   `csrc/mask_shim.h` 头注释、`crates/lightamer-pipeline/tests/mask_oracle.rs` 模块注释、
   `crates/lightamer-oracle/src/lib.rs` 两个探针 docstring 删掉「链上无几何模块」假前提，
   写明被 22 MP 读数推翻的经过。

### Q1 事实字段

- `RawFacts` 增 `uncropped_width: i32` / `uncropped_height: i32`（紧跟 `p_height`），类型同
  `p_width`；来源 = 解码层 `crates/lightamer-decode/src/image.rs:118-121`
  `RawMetadata.uncropped_width/height`（填充于 `:522-523`，= rawspeed `getUncroppedDim()`；
  不是 `p_width + crop_x`——DNG 的 right/bottom 也非零）。文档写明「管线输入的未裁剪尺寸；
  形状按它归一化」。
- `PartialEq` / `Hash` 手工实现同批折入；`crates/lightamer-pipeline/src/cache.rs` `mix_raw`
  在 `p_height` 后折两字段（图像键随它变），`every_image_fact_flips_the_key` 的 flips 数组
  19 → 21。
- `fill_facts`：`i32::try_from(meta.uncropped_width/height)`，溢出照 `p_width` 的
  `ErrorCode::Internal`。
- **字面量**：实为 **33 处构造**（`RawFacts {` 文本 49 处 − struct/impl/`fn … -> RawFacts` 签名
  16 处）。33 处全部 `crop_x = crop_y = 0` → `uncropped_width/height` 取对应 `p_width/p_height`
  表达式（逐处清单见 §4）。规则 `uncropped = p_width + crop_x`（right/bottom 不在 `RawFacts`）；
  唯一非零裁剪的真实构造是 `decode/src/pipe.rs:145`（取 `meta.uncropped_*`）。

### Q2 坐标空间

`lightamer_blend::mask` 新增 `CropSpace`（实现 `MaskSpace`）：装载器裁剪的平移。

```text
CropSpace { dx: f32, dy: f32 }            // dx = crop_x as f32, dy = crop_y as f32
roi_to_input(p) = [p[0] + dx, p[1] + dy]  // = rawprepare distort_backtransform
input_to_roi(p) = [p[0] - dx, p[1] - dy]  // = rawprepare distort_transform
```

**不乘 ROI scale**（评审 1）：`rasterize` 在调 space 之前已把区域像素乘 `1/scale`
（`mask.rs:439,529,583`，上游 `circle.c:1179,1297`），space 两侧都是输入图像素。上游
rawprepare 的因子 `buf_in.scale / piece->iscale`（`rawprepare.c:218,243`）中 `buf_in.scale`
由尺寸行走恒为 1.0（`pixelpipe_hb.c:4061,4073`），`piece->iscale` 是输入帧相对整张 raw 的比例
（`pixelpipe_hb.c:555`；我方管线输入恒全分辨率 = 1），故因子为 1，偏移恒为 `(left, top)`。
零裁剪（`dx == dy == 0`）时与 `IdentitySpace` 逐位等价，既有读数不变。`MaskSpace` 的 trait
文档写明两侧单位（`roi_to_input`：模块输入像素 → 输入图像素；`input_to_roi` 反向）。
`RoiGeometry.image_width/image_height` 的文档改为「未裁剪的管线输入尺寸（上游
`pipe->iwidth/iheight`）」；`RoiGeometry.scale` 仍然只用于 ROI 像素 ↔ 模块输入像素的换算。

### Q3 管线接缝

- `apply_blend` / `run_untiled` / `run_tiled` 的三个 `image_width, image_height: u32` 参数换成
  `image: &ImageInfo`（生产调用点 4 处：`render.rs:636,653,1290,1440`；本文件测试的 3 处
  `apply_blend(…, 8, 8)` 改传 `&ImageInfo::new(8, 8, ColorSpace::Rgb)`）。
- 整幅守卫继续用 `image.width/height`（有效区 = 我们的管线输入；判「区域是不是整幅」）。
- mask 分支：`image.raw` 为 `Some(raw)` → 光栅化尺寸 = `raw.uncropped_*`（`u32::try_from`，
  失败 = `RenderError::Frame`），空间 = `CropSpace::new(raw.crop_x, raw.crop_y)`；
  `None` → 有效区尺寸 + `IdentitySpace`。`RoiGeometry` 的 `x/y/width/height/scale` 取
  `geo.output`。
- `chain.rs` 的成形蒙版守卫逻辑不动（非恒等模块变换仍 `ChainError::MaskGeometry`，归
  B14-3a）。注释按真实机制写：我方 rawprepare 把裁剪建模成 `roi_out`（params 非零时
  `iop-raw/modules/rawprepare/mod.rs:444-460` 裁框），下游带蒙版节点会被整幅守卫按
  `geo.input.width != image.width` 拒绝；装载器裁剪是解码侧事实、链上没有对应模块变换，
  由新 `CropSpace` 承担。

### Q4 对照架（纯追加）

- `extract.sh` `mask` 条目 +2：`mask_rawprepare_transform.inc`（`rawprepare.c:208-231`）、
  `mask_rawprepare_backtransform.inc`（`:233-256`），文件 blob `79f724de`；manifest 403 → 405。
- `csrc/mask_shim.h`：补 `dt_iop_rawprepare_data_t { int left, top; }`；`dt_iop_roi_t` 前置；
  `dt_dev_pixelpipe_t` 增 `int crop_x, crop_y;`（桩的 crop 通道，避免全局量）；
  `dt_dev_pixelpipe_iop_t` 增 `void *data; dt_iop_roi_t buf_in; float iscale;`。
- `csrc/mask_tu.c`：两段 rawprepare 片段 include 在桩**之前**；两个 `dt_dev_distort_*` 桩不再
  恒等——用 `pipe->crop_x/crop_y` 组一个栈上 `data` + 栈上 `piece`（`buf_in.scale = 1.0f`、
  `iscale = 1.0f`，与 Rust 的 `CropSpace` 同一模型），调逐字 `distort_transform` /
  `distort_backtransform`。`MaskRegion` 增 `crop_x/crop_y: i32`；wrapper 存进 `pipe.crop_*`
  并透传 FFI。
- `README.md`「B14-1a additions」、`mask_shim.h` 头注释、`mask_oracle.rs` 模块注释、
  oracle `src/lib.rs` 两个探针 docstring 全部改成事实（含被 22 MP 读数推翻）。

### Q5 门

1. **对照架逐位门**（`mask_oracle.rs`，快测）：新法 `cropped_region_matches_oracle_bitwise`。
   未裁剪 5920×3950、crop (140,96)、有效区 5760×3840；circle + gradient × scale {1.0, 0.5, 0.25}，
   区域是**跨羽化带的小窗口**（circle 用 64×48 / 32×24 / 16×12，渐变用 1200×800 / 600×400 /
   300×200），全部采样 `to_bits` 相等；保留「平面含 0<v<1」非空断言（平凡全零/全一即红）。
   **每形状每 scale 带正对照**：同一形状改用「有效区尺寸 + crop 0 + IdentitySpace」再跑，
   两次平面必须逐位不同（= B14-1a 的错模型；窗口跨羽化带保证差异必然存在）。既有 3 法断言
   零改，只补 `region()` 的 `crop_x/crop_y = 0`（结构体新字段的机械要求）。
2. **接线门**（`render.rs` 测试模块，快测）：`RawFacts { uncropped 200×100, crop 40/10,
   p 160×90, … }` + 160×90 帧 + 圆（center 0.5/0.5, r 0.2, b 0.05，整幅 region）：
   未裁剪中心 (100,50) 减 crop = (60,40) → alpha == 1.0；关于有效区中心 (80,45) 对称的
   (100,50) → alpha == 0.0（错接线下两点都非 1 非 0）。接线被拆掉（用回有效区尺寸或恒等
   空间）即红。
3. **缓存键**：`every_image_fact_flips_the_key` +2 flips（uncropped_width/height）。
4. **22 MP 整链门**（最终代码态）：`mask_probe_baseline_reads_the_group` 保持过；
   `mask_shapes_match_baseline`（圆 + 渐变）与 `mask_engine_export_matches_probe` 过四硬门。
   位移 140/96 px 远超 ±1 px 与四硬门容差（评审 11）。
5. **零裁剪样张不回退**：RW2 圆 + 渐变对基线四硬门，写成 `#[ignore]` 新法。

### Q6 评审意见 → 处置（`B141AF-design-review.log` 首行 `NO-GO / 14 issue`，编号 1:1；
第二轮 `GO / 4 issue` 见下）

| # | 意见 | 处置 |
|---|---|---|
| 1 | `CropSpace` 不能乘 `roi.scale`；space 两侧已是输入图像素，因子恒 1 | 收：Q2 改为 `dx = crop_x as f32`，写明 `buf_in.scale=1`/`iscale` 论证 |
| 2 | 新 oracle 的 scale 扫频会把错模型钉成参考；shim 须 `buf_in.scale=iscale=1`、窗口随 scale 缩 | 收：Q4 固定 1.0/1.0；Q5 窗口按 `w·scale` 缩（64×48 → 32×24 → 16×12 等） |
| 3 | 桩拿不到 piece；rawprepare 片段须在桩前 include | 收：pipe 增 `crop_x/crop_y`，桩内栈上 piece；片段 include 前移 |
| 4 | 字面量 33 处不是 45 | 收：Q1 改 33，§4 按 33 处列 |
| 5 | 「≈0.31」算不出；(100−40, 50−10) = (60,40) 不是 (60,35) | 收：Q5 改 (60,40)/(100,50)，删数字断言，只断言 1.0/0.0 |
| 6 | `region()` 要补 crop 字段；「恒等」假前提还写在 mask_oracle 模块注释与 oracle docstring | 收：Q4/Q5 列全四处注释；既有断言不变、构造补字段 |
| 7 | `MaskSpace` 文档单位要写明 | 收：Q2 补两侧单位 |
| 8 | `&ImageInfo` 还牵动 render.rs 三处测试调用 | 收：Q3 写 4 生产 + 3 测试点 |
| 9 | rawprepare 非零 params 走 roi_out 裁剪、被整幅守卫拒；注释理由要改 | 收：Q3 按该机制重写注释 |
| 10 | 整帧 88MB 不算快测；窗口须跨羽化带才有正对照 | 收：Q5 改小窗口 + 非空断言 |
| 11 | 22 MP 门够用 | 记 |
| 12 | 硬规则无违反；rawprepare/mod.rs:33 旧注可顺手修 | 记；旧注不在本 lane 允许路径（红线 5），留挂账 |
| 13 | Q1 类型/来源与 Q4 行号正确 | 记 |
| 14 | Q2 符号/次序正确 | 记 |

第二轮 `B141AF-design-review2.log` = `GO / 11 issue`（条目 1-4 = 本轮实质问题，5-11 = 逐项复核确认）：1) 33 处构造 = 32 字面量 + 1 动态
→ §4 与 Q1 已按此改写；2) `piece->iscale` 定义反向 → 本轮 Q2 已改为「整张 raw 相对输入帧的比例
（FULL 时 1）」；3) §1.1 的 `bufSize_mipmap` 引用行号 445-460 → 430 已改；4) 新 oracle 窗口
坐标未钉 → Q5 与用例已钉到既有坐标 (3820,1890,64,48)/(1900,950,32,24)/(945,470,16,12) 与
渐变三窗，并保留每窗非空断言。

## 3 实现（按路径）

| 路径 | 改动 |
|---|---|
| `crates/lightamer-iop-traits/src/image.rs` | `RawFacts` 增 `uncropped_width/height: i32`（文档写明未裁剪整张 raw、形状按它归一化）+ `PartialEq`/`Hash` 折入 + 样张字面量。 |
| `crates/lightamer-decode/src/pipe.rs` | `fill_facts`：`i32::try_from(meta.uncropped_width/height)`，溢出 `Internal`。 |
| 32 处 `RawFacts` 字面量（31 处脚本 + `image.rs` 样张）+ 新接线测试 1 处 | 机械补两字段；全为 crop 0 → 值 = `p_width/p_height`（清单 §4）。 |
| `crates/lightamer-blend/src/mask.rs` | 新增 `CropSpace`（`dx/dy = crop as f32`，`roi_to_input` 加、`input_to_roi` 减）；`MaskSpace` trait 文档写明两侧单位；`RoiGeometry.image_width/height` 文档改为未裁剪尺寸；模块注释改坐标架。 |
| `crates/lightamer-blend/src/lib.rs` | re-export `CropSpace`。 |
| `crates/lightamer-pipeline/src/render.rs` | `apply_blend`/`run_untiled`/`run_tiled` 的 `u32` 尺寸参数换成 `&ImageInfo`；mask 分支从 `image.raw` 取未裁剪尺寸 + `CropSpace`（非 RAW = 有效区 + `IdentitySpace`）；整幅守卫仍用 `image.width/height`；+1 接线测试。 |
| `crates/lightamer-pipeline/src/chain.rs` | `MaskGeometry` 文档 + 守卫注释按真实机制重写（逻辑不动）。 |
| `crates/lightamer-pipeline/src/cache.rs` | `mix_raw` 折两新字段；`every_image_fact_flips_the_key` 19 → 21。 |
| `crates/lightamer-history/src/settings.rs` | `canonical_json` 拆两支（opacity → `BLEND_OPACITY_KEY`；mask → `"mask"`）；非有限 mask 测试断言 `param == "mask"`。 |
| `crates/lightamer-oracle/tools/extract.sh` | `mask` 条目 +2 行；manifest 守卫 403 → 405。 |
| `crates/lightamer-oracle/upstream/MANIFEST.md` | `rawprepare` 节 +2 行（`79f724de`，208-231 / 233-256）。 |
| `crates/lightamer-oracle/build.rs` | 两个 `.inc` 入 `UPSTREAM_SOURCES`。 |
| `crates/lightamer-oracle/csrc/mask_shim.h` | 假定前提改事实；`dt_iop_roi_t` 前置；pipe 增 `crop_x/crop_y`；`dt_iop_rawprepare_data_t`；iop 增 `data/buf_in/iscale`。 |
| `crates/lightamer-oracle/csrc/mask_tu.c` | rawprepare 片段前移；两个 `dt_dev_distort_*` 桩按 `pipe.crop_*` 组栈上 piece（`buf_in.scale = iscale = 1`）调逐字片段；wrapper/FFI 增 crop 参数。 |
| `crates/lightamer-oracle/src/lib.rs` | `MaskRegion` 增 `crop_x/crop_y`；两个 FFI 声明/调用透传；两探针 docstring 改事实。 |
| `crates/lightamer-pipeline/tests/mask_oracle.rs` | 模块注释改事实；`region()` 补 crop 0 + `region_with_crop`/`roi_uncropped` 辅助；新 2 法（circle/gradient 裁剪架，含正对照）。 |
| `apps/lightamer-cli/tests/mask_gate.rs` | `RW2` 样张；`run_masked_variant` 按 `Sample` 组 XMP；引擎门补 prefs 前后对；新 `#[ignore]` 零裁剪门。 |
| `docs/PIPELINE.md`、`docs/ORACLE-BASELINE.md`、`crates/lightamer-oracle/README.md` | 坐标架正本 + §20 读数 + 片段清单/假前提改正。 |

## 4 字面量清单（`RawFacts { … }`，全部 crop 0 → `uncropped = p_width/p_height`）

| 文件:行（uncropped_width） | 取值 | 文件:行 | 取值 |
|---|---|---|---|
| engine/render.rs:2744 | 64 | iop-raw/tests/hotpixels_oracle.rs:389 | 64 |
| iop-color/colorin/mod.rs:1158 | 64 | iop-raw/tests/hotpixels_oracle.rs:418 | 64 |
| iop-color/colorout/mod.rs:862 | 64 | iop-raw/tests/rawprepare_oracle.rs:279 | 64 |
| iop-color/temperature/mod.rs:1255 | 64 | iop-traits/src/image.rs:520 | 9568 |
| iop-color/tests/temperature_oracle.rs:283 | 64 | iop-traits/src/module.rs:591 | 64 |
| iop-display/gamma/mod.rs:319 | 64 | iop-traits/src/state.rs:265 | 64 |
| iop-display/highlights/mod.rs:1128 | 64 | pipeline/src/cache.rs:886 | 9568 |
| iop-display/tests/exposure_oracle.rs:106 | 64 | pipeline/src/render.rs:2240（新接线测试） | 200 |
| iop-display/tests/highlights_oracle.rs:339 | edge_i | testkit/cacorrect_stream.rs:47 | `i32::try_from(edge)…` |
| iop-display/tests/highlights_window.rs:45 | edge_i | testkit/colorin_chain_oracle.rs:418 | `i32::try_from(edge)…` |
| iop-geom/tests/cacorrect_oracle.rs:190 | `width as i32` | testkit/exposure_stream.rs:173 | `i32::try_from(edge)…` |
| iop-geom/tests/crop_oracle.rs:50 | pw | testkit/highlights_stream.rs:48 | `i32::try_from(edge)…` |
| iop-geom/tests/lens_oracle.rs:163 | `image.width as i32` | testkit/highlights_tiling_laplacian.rs:57 | `i32::try_from(edge)…` |
| iop-raw/demosaic/mod.rs:919 | 64 | cli/develop_probe.rs:735 | 64 |
| iop-raw/hotpixels/mod.rs:781 | 64 | cli/tests/default_chain.rs:52 | w |
| iop-raw/rawprepare/mod.rs:660 | 64 | cli/tests/lens_gate.rs:568 | 64 |
| iop-raw/tests/demosaic_oracle.rs:338 | edge_i | `decode/src/pipe.rs:163`（真实构造） | `meta.uncropped_width` |

`uncropped_height` 与同点 `p_height` 一一对应（同表）。`grep -rn "RawFacts {"` 的 49 处文本命中
= 33 处构造（32 字面量 + `pipe.rs` 动态）+ 16 处类型/签名（评审 4 的两轮校正）。

## 5 对照架新增（纯追加）

- 两个逐字片段：`mask_rawprepare_transform.inc`（`src/iop/rawprepare.c:208-231`）、
  `mask_rawprepare_backtransform.inc`（`:233-256`），blob `79f724de`；`extract.sh mask
  --check` 16/16 OK，`--pincheck` OK，manifest 405 行。
- `mask_shim.h` / `mask_tu.c` / `src/lib.rs` 的裁剪通道（§3）；`MaskRegion` 两个新字段。
- 既有 3 个 oracle 法断言零改（`region()` 只补 crop 0，结构体新字段的机械要求）。

## 6 门的用例表

| 法（文件） | 输入 | 读数 |
|---|---|---|
| `mask_oracle::circle_matches_oracle_bitwise`（既有） | 7 组合成 ROI | 全部 `to_bits` 相等（复跑） |
| `mask_oracle::gradient_matches_oracle_bitwise`（既有） | 6 组 | 同上 |
| `mask_oracle::multi_shape_fold_matches_the_group_expressions`（既有） | 2 配置 | 同上 |
| `mask_oracle::cropped_circle_matches_oracle_bitwise`（新） | 未裁剪 5920×3950、crop 140/96；窗口 (3820,1890,64,48,1)、(1900,950,32,24,0.5)、(945,470,16,12,0.25) | 逐位相等；每窗有 0<v<1；正对照（有效区 5760×3840 + crop 0）逐位不同 |
| `mask_oracle::cropped_gradient_matches_oracle_bitwise`（新） | 同帧；窗口 (2600,1700,1200,800,1)、(1300,850,600,400,0.5)、(650,425,300,200,0.25) | 同上 |
| `render::blended_mask_normalizes_against_the_uncropped_sensor`（新） | uncropped 200×100、crop 40/10、p 160×90、圆 r 0.2 b 0.05 | alpha(60,40)=1.0、alpha(100,50)=0.0 |
| `cache::every_image_fact_flips_the_key`（扩） | +2 flips | 全 21 个字段翻转都换键 |
| `settings::non_finite_mask_refuses_instead_of_mangling`（改） | NaN 圆心 | `OutOfRange { param: "mask" }` |
| `mask_gate::mask_probe_baseline_reads_the_group`（22 MP） | 探针 | 见 §8 |
| `mask_gate::mask_shapes_match_baseline`（22 MP） | 圆 / 渐变 | 见 §8 |
| `mask_gate::mask_engine_export_matches_probe`（22 MP） | 引擎 vs 探针 | 见 §8 |
| `mask_gate::mask_zero_crop_sample_matches_baseline`（新，`#[ignore]`） | RW2 圆 / 渐变 | 见 §8 |

## 7 「产品代码改动 → 改坏会红的测试」对照表

| 改动 | 改坏会红的测试 |
|---|---|
| `RawFacts` 两字段 + `PartialEq`/`Hash` + `mix_raw` | `cache::every_image_fact_flips_the_key`（unprec 两个 flip） |
| `fill_facts` 取 `meta.uncropped_*` | 22 MP 整链门（读错尺寸即形状错位）+ 解码 `pipe` 快测 |
| `CropSpace` 符号/次序 | `mask_oracle::cropped_{circle,gradient}_matches_oracle_bitwise`（逐位） |
| `apply_blend` 从 `image.raw` 取未裁剪尺寸 + `CropSpace` | `render::blended_mask_normalizes_against_the_uncropped_sensor`（拆掉接线即 (60,40)≠1 或 (100,50)≠0）+ 22 MP 整链门 |
| `apply_blend` 整幅守卫用 `image.width/height` | `render::apply_blend_refuses_a_mask_off_the_identity_geometry` |
| `canonical_json` 拆支 | `settings::non_finite_mask_refuses_instead_of_mangling` |
| oracle 片段/桩/通道 | `mask_oracle` 5 法 + `extract.sh mask --check`（改字节即红） |
| `mask_gate` RW2/prefs | `mask_zero_crop_sample_matches_baseline` / 引擎门 |

## 8 全套校验命令与结果（2026-12-09，最终代码态 `203c84db` 起）

| # | 命令 | 结果 |
|---|---|---|
| 1 | `Scripts/machine-guard.sh` | 多次 `GUARD PASS`（free 47–51%，见 §8.1） |
| 2 | `CI=1 cargo fmt --all --check` | 0 diff |
| 3 | `CI=1 cargo build --workspace --all-targets --locked` | exit 0，零 warning/error（全输出核过）；改动目标强制重编 `cargo rustc -p lightamer-cli --test mask_gate -- -C debuginfo=0` 亦零 warning |
| 4 | `Scripts/rust-test.sh` 的 clippy 行（CARGO_INCREMENTAL=0，`-D warnings` + 六条） | 0 warning / 0 error（工作区全量） |
| 5 | `CI=1 Scripts/rust-test.sh`（两次：`203c84db` 前后各一轮） | 前一轮 **1498/0/57**（基线 1495/0/56：+2 oracle + 1 接线，+1 RW2 ignore）；最终态（自审 E1/m1 两法之后）**1500/0/57**（+2：`decode_facts_carry_the_uncropped_sensor_size`、`raw_facts_compare_and_hash_the_uncropped_size`） |
| 6 | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` | exit 0，31 crate |
| 7 | `cargo xtask layers` / `check-order-sync --upstream …/refs/dt-master` / `check-no-iop-names` / `check-ashift-manual` / `check-oracle-symbols` | 全 OK：31 crates / 97 模块 / 97 名 4 根干净 / 13 字段 / 3 archives 463 符号（+2 蒙版探针）无重复 |
| 8 | `cargo deny check` | `advisories ok, bans ok, licenses ok, sources ok`（既有 yanked 警告不归本 lane） |
| 9 | `Cargo.lock` | `git diff` 为空（零改动） |
| 10 | `extract.sh mask --check` / `--pincheck`；既有 `blend`/`blend-params` 条目 | 16/16 OK、3/3、5/5；PINCHECK OK（405 行） |
| 11 | `node ohmyrust.mjs audit`（blend/pipeline/history/iop-traits/decode/oracle） | history/iop-traits PASS；其余报既有约定差（多行 `SAFETY` 注释、bool 参数、`#[allow]` 无 reason）——无一落在本 lane 新代码的行上，按 AGENTS 只记录不处置 |
| 12 | `CI=1 Scripts/rust-budget.sh` | overall **PASS**（target 19032MB ≤ 20GB；ui rebuild 89s ≤180s、iop-color check 13s，两条 advisory UNRELIABLE = swap 7910MB/load1 3.88 环境噪声） |

### 8.1 22 MP 门的状态（内存线）

| 时刻 | free | 动作 |
|---|---|---|
| 07:47–08:02 | 47–49% | 三次当场量（第 1 次在 release 门二进制构建后、两次在空转 5/15 分钟后），全部 < 55% 线；按红线 9「不满足如实写未跑 + 读数、不循环重试」 |
| 08:33–09:30 | 50–52%（09:00 一次 57% 瞬态） | 三轮看护窗（20/25/25 分钟，要求连续三次 ≥55 再当场复核）：09:00 达 57% 后起跑当场量 48%，编译阶段即中止；余全部未达线。见 §8.3 |

### 8.3 22 MP 门读数

**未跑**（红线 9）。当场读数：07:47 release 构建后 49%；08:02 空转 15 分钟后 47%；08:28–08:33
空转后 51%；08:48 全套测试后 52%；09:00 单次达 57 后立刻回 48（压缩器抖动）——该次起跑后
当场量 48% < 55%，**在编译阶段即中止**（`pkill` 自家测试进程，未进任何 `darktable-cli`/22 MP
渲染）；随后 09:17 连续六次读数 50–51%。09:05–09:30 的看护窗（要求连续三次 ≥55 再当场复核）
未达线。按红线 9 记「未跑 + 读数、不循环重试」。

因此本 lane 的跨实现证明 = 逐位对照架（C 逐字片段 ⊇ 两段 rawprepare 变换，全部采样
`to_bits` 相等，含 1.0/0.5/0.25 三档与有效区正对照）+ 合成接线门（(60,40)=1 / (100,50)=0）；
22 MP 四硬门读数留待收割方在内存达线的环境补跑（命令见 `mask_gate.rs` 文件头）。

## 9 偏差

1. **`RawFacts` 字面量数**：实为 33 处构造（32 字面量 + `decode/src/pipe.rs` 动态）；两轮评审校正了塔台读数（45 → 33）。新接线测试再加 1 处字面量。
2. **`CropSpace` 不乘 ROI scale**：设计评审第 1 轮纠正——`rasterize` 调 space 前已除过 scale，偏移恒为装载器裁剪像素；对照架 C 侧用 `buf_in.scale = iscale = 1` 同一模型。
3. **`mask_shim.h` 的裁剪通道用 `pipe.crop_x/crop_y`**（桩的入参没有 piece）：桩内组栈上 `data` + `piece`，不进全局量；与逐字片段的 `d->left * scale` 逐位等价。
4. **自审 E1 的落点**：红线 5 不许动 `crates/lightamer-decode/tests/probe.rs`，故 `fill_facts` 的快测守卫落在允许的 `apps/lightamer-cli/tests/mask_gate.rs`（元数据探针，0.5s，样本缺席即跳过）。
5. **`crates/lightamer-iop-raw/src/modules/rawprepare/mod.rs:33` 的旧注**（「lightamer-iop-traits is frozen this wave」）评审建议顺手修，但该文件不在本 lane 允许路径（只许机械补 `RawFacts` 字段），记挂账。
6. **`apps/lightamer-cli/README.md` 未改**：其探针选项段不涉及坐标架（grep 无蒙版坐标表述）。
7. **前提教训（B14-1a 漏检根因）**：预检写「链上没有几何模块时坐标变换就是恒等」，而门用的
   22 MP DNG 恰好有非零装载器裁剪（5920×3950 / crop 140/96）——「A 等于 B」的前提只用零裁剪
   样张验过，从未用会变的那张样本证。本批的处置：对照架不再拿前提当条件，两个 `dt_dev_distort_*`
   桩改调逐字 rawprepare 片段；新逐位门用非零裁剪样本，并把 B14-1a 的错模型当正对照（必须逐位
   不同）；接线门钉死 (60,40)=1 / (100,50)=0。凡「A 等于 B」的守卫，今后必须用使 A≠B 的样本
   去证。
8. **`RawFacts` 的 right/bottom 不建模**：`uncropped = p_width + crop_x` 只在合成样张的 crop 0 场合使用；真实构造取 `getUncroppedDim()`（评审 11 的三样张读数即证）。

## 10 挂账

- **B14-3a**：非装载器模块级坐标变换（flip/crop/ashift/lens 之前/之后）、缩放 ROI 的蒙版、完整失效矩阵、降采样预览容差（预览路径若携带 raw 事实，整幅守卫只查 scale=1 与有效区尺寸，拦不住尺寸/比例不一致——自审 D 节登记）。
- `rawprepare/mod.rs:33` 旧注（超出本 lane 路径）。
- `MaskSpec` 的 raster 来源、其余 fold 算子、ellipse/path：B14-1b/1c 原挂账不变。

## 11 风险

- `erff` 走 libSystem（B14-1a 先例）；换 libm 时逐位门先红。
- 对照架 scale {0.5, 0.25} 的自洽性依赖「两侧同一 `buf_in.scale/iscale` 模型」（C 与 Rust 同设 1），上游真实预览管线的 `iscale` 语义不在本波范围（B14-3a）。
- 22 MP 门若因内存线未跑，跨实现证明只剩逐位对照架 + 合成接线法。

## 12 自审处置（`B141AF-review.log` 首行 `FAIL / 1 error + 2 minor`，编号 1:1）

| # | 意见 | 处置 |
|---|---|---|
| E1 | `fill_facts` 的 uncropped 映射无会红的快测（改成 `meta.width/height` 全绿） | **收**：`mask_gate.rs` 新增 `decode_facts_carry_the_uncropped_sensor_size`（A7R5 元数据探针：p 9568×6376 / uncropped 9728×6656 / crop 0），0.5s |
| m1 | 两新字段的 `PartialEq`/`Hash` 折入无测试 | **收**：`mask_gate.rs` 新增 `raw_facts_compare_and_hash_the_uncropped_size`（width/height 各翻一次 `assert_ne!` + hash） |
| m2 | 22 MP 读数未落账，§6 指向不存在的 §8，结论头未填 | **收**：§6 指向现存 §8；§8.1/8.3 记读数与时间线；结论头按实跑填 |

自审两处反向对照（R1 `CropSpace` 符号取反 → `cropped_circle` 红；R2 接线退回有效区尺寸 → 接线法红）已复核；`git status --porcelain --untracked-files=no` 空。

## 13 验收清单

- [x] 第 1 节读数复核（三样张 `decode --dump` + 钉子源码行号）
- [x] 设计评审两轮：`NO-GO / 14 issue` → 修订 → `GO / 4 issue`，两轮逐条处置（§2 Q6 + 本轮四条）
- [x] `RawFacts` 两字段 + `fill_facts` + 33 处构造（清单 §4）+ 缓存键
- [x] `CropSpace` + 管线接缝（`&ImageInfo`）+ 守卫注释
- [x] 对照架两段逐字片段 + 桩改造 + `MaskRegion` crop（`--check` 16/16、`--pincheck` OK、manifest 405）
- [x] 逐位门：既有 3 法零回退 + 新 2 法（含正对照）
- [x] 接线门（(60,40)=1 / (100,50)=0）
- [x] `fill_facts`/eq/hash 快测守卫（自审 E1/m1）
- [x] Q0 三件（诊断键、引擎门 prefs、文档）
- [x] 全套 1498/0/57 + 静态门全绿 + `Cargo.lock` 零改动
- [ ] 22 MP 三法 + RW2 零裁剪门：**未跑**（内存线 <55%，读数与中止记录见 §8.3），命令与断言就位
- [x] 独立自审 `FAIL / 1 error + 2 minor` 全处置
