# fixtures/oracle — 官方对照夹具（A5）

`emit-xmp` 写给 darktable 5.6.2 官方包读的 XMP。单向：只写不读（A-12）。

## 文件

- `expected-g1-exposure.xmp`：曝光 +1EV 单条历史（逐字节拷自 spike 探针
  `decode-oracle-evidence/g1m-exposure.xmp`，5.6.2 实渲验证过）。
- `expected-g2-exposure-flip.xmp`：曝光 +1EV + 水平翻转两条（同上拷自 `g2m`）。
- `expected-g3-lens.xmp`：lens unset 单条（`LensParams::auto_lensfun` 生成，B8-4c 整链门用）。
- `expected-g4-ashift.xmp`：ashift 手动路径单条（13 个手动 cell，`cropmode` 固定 0；B10-2 整链门用）。
- `expected-g5-rgbcurve.xmp`：rgbcurve 全默认单条（B11-1 整链门用）。
- `expected-g6-rgbcurve.xmp`：rgbcurve S 曲线单条（三插值 + 独立 + 补偿开；B11-1 整链门用）。
- 本说明：六模块的参数布局。`lightamer-cli` 的 `emit_xmp` 单元测试断言输出与上四者逐字节相同。

## XMP 规则（spike 实证）

- 最小历史（只写改过的模块）+ `auto_presets_applied="0"` + `xmp_version="4"`；
  darktable 按本机逐项补默认。`iop_order_version` 可省略。
- **禁 XML 注释**：前导 `<!-- … -->` 致整读失败（`probe-comment.xmp` 复现）。
- 参数 hex 小写直写；darktable **写出**时默认 `only large entries`——>100B 才压缩（`always` 则全压），
  ≤100B 直写；**读入**任意长度的不压缩 hex 都可以（`src/common/exif.cc:4136-4153`），
  lens 356B / ashift 892B 均直写；420B 的 blend 块同样直写。无自带蒙版的条目沿用
  `blendop_version="10"` + 压缩默认 blob（B14-0b 前全部条目；带不透明度的条目见「blend」节）。

## exposure：`dt_iop_exposure_params_t`，modversion 7，28 字节 LE

出自上游 `src/iop/exposure.c`，三版本（`release-5.6.2` @ `908607e556`、
`release-5.7.0` @ `e5330da743`、`master` @ `679d594f5d`）结构体逐字节相同，
+1EV 夹具值见右列（`emit-xmp --exposure-ev 1` 写法）：

| 偏移 | 字段 | C 类型 | 字节 | 夹具值 |
|---|---|---|---:|---|
| 0 | `mode` | `dt_iop_exposure_mode_t`（enum = int32） | 4 | 0 = `EXPOSURE_MODE_MANUAL` |
| 4 | `black` | float | 4 | 0.0 |
| 8 | `exposure` | float | 4 | 1.0 |
| 12 | `deflicker_percentile` | float | 4 | 50.0 |
| 16 | `deflicker_target_level` | float | 4 | −4.0 |
| 20 | `compensate_exposure_bias` | gboolean（int32） | 4 | 0 = FALSE |
| 24 | `compensate_hilite_pres` | gboolean（int32） | 4 | 1 = TRUE |

`sizeof`/`offsetof` 经 clang 实测（LP64，见 `docs/ORACLE-BASELINE.md` §方法）；
+1EV 整块 hex：`00000000 00000000 0000803f 00004842 000080c0 00000000 01000000`。

## flip：`dt_iop_flip_params_t`，modversion 2，4 字节 LE

出自上游 `src/iop/flip.c`，三版本结构体逐字节相同：

| 偏移 | 字段 | C 类型 | 字节 | 夹具值 |
|---|---|---|---:|---|
| 0 | `orientation` | `dt_image_orientation_t`（enum = int32，定义在 `src/common/image.h`） | 4 | 2 = `ORIENTATION_FLIP_X`（水平翻转） |

## lens：`dt_iop_lens_params_t`，modversion 10，356 字节 LE

出自上游 `src/iop/lens.cc` @ 钉点 `0217b5f1d5`（只此一版，全 4 字节对齐无填充）；
unset 夹具（`auto_lensfun`：method=1 其余零，基线走自动识别）：

| 偏移 | 字段 | C 类型 | 字节 | 夹具值 |
|---|---|---|---:|---|
| 0 | `method` | `dt_iop_lens_method_t`（enum = int32） | 4 | 1 = `LENSFUN` |
| 4 | `modify_flags` | `dt_iop_lens_modflag_t`（enum = int32） | 4 | 0（unset 腿整体替换） |
| 8 | `inverse` | `dt_iop_lens_mode_t`（enum = int32） | 4 | 0 |
| 12 | `scale` | float | 4 | 0.0 |
| 16 | `crop` | float | 4 | 0.0 |
| 20 | `focal` | float | 4 | 0.0 |
| 24 | `aperture` | float | 4 | 0.0 |
| 28 | `distance` | float | 4 | 0.0 |
| 32 | `target_geom` | `dt_iop_lens_lenstype_t`（enum = int32） | 4 | 0 |
| 36 | `camera` | `char[128]` | 128 | 全零 |
| 164 | `lens` | `char[128]` | 128 | 全零 |
| 292 | `tca_override` | gboolean（int32） | 4 | 0 = FALSE |
| 296 | `tca_r` | float | 4 | 0.0 |
| 300 | `tca_b` | float | 4 | 0.0 |
| 304 | `cor_dist_ft` | float | 4 | 0.0 |
| 308 | `cor_vig_ft` | float | 4 | 0.0 |
| 312 | `cor_ca_r_ft` | float | 4 | 0.0 |
| 316 | `cor_ca_b_ft` | float | 4 | 0.0 |
| 320 | `scale_md_v1` | float | 4 | 0.0 |
| 324 | `md_version` | `dt_iop_lens_embedded_metadata_version`（enum = int32） | 4 | 0 |
| 328 | `scale_md` | float | 4 | 0.0 |
| 332 | `has_been_set` | gboolean（int32） | 4 | 0 = FALSE（unset） |
| 336 | `v_strength` | float | 4 | 0.0 |
| 340 | `v_radius` | float | 4 | 0.0 |
| 344 | `v_steepness` | float | 4 | 0.0 |
| 348 | `reserved[2]` | float[2] | 8 | 0.0 |

## ashift：`dt_iop_ashift_params_t`，modversion 5，892 字节 LE

出自上游 `src/iop/ashift.c` @ 钉点 `0217b5f1d5`（`MAX_SAVED_LINES=50`；全 4 字节对齐无填充）；
夹具值 = `rotation 3.0, lensshift_v 0.2, lensshift_h -0.15, shear 0.05, f_length 50.0,
crop_factor 1.5, orthocorr 80.0, aspect 1.25, mode 1, cl 0.05, cr 0.95, ct 0.1, cb 0.9`：

| 偏移 | 字段 | C 类型 | 字节 | 夹具值 |
|---|---|---|---:|---|
| 0 | `rotation` | float | 4 | 3.0 |
| 4 | `lensshift_v` | float | 4 | 0.2 |
| 8 | `lensshift_h` | float | 4 | −0.15 |
| 12 | `shear` | float | 4 | 0.05 |
| 16 | `f_length` | float | 4 | 50.0 |
| 20 | `crop_factor` | float | 4 | 1.5 |
| 24 | `orthocorr` | float | 4 | 80.0 |
| 28 | `aspect` | float | 4 | 1.25 |
| 32 | `mode` | `dt_iop_ashift_mode_t`（enum = int32） | 4 | 1 = SPECIFIC |
| 36 | `cropmode` | `dt_iop_ashift_crop_t`（enum = int32） | 4 | 0 = OFF（本仓不算自动裁剪；commit 不读） |
| 40 | `cl` | float | 4 | 0.05 |
| 44 | `cr` | float | 4 | 0.95 |
| 48 | `ct` | float | 4 | 0.1 |
| 52 | `cb` | float | 4 | 0.9 |
| 56 | `last_drawn_lines[200]` | float[200] | 800 | 全零 |
| 856 | `last_drawn_lines_count` | int | 4 | 0 |
| 860 | `last_quad_lines[8]` | float[8] | 32 | 全零 |

`sizeof`/`offsetof` 经 clang 实测；`lightamer_oracle::ashift_params_size()`（逐字 TU 的
`params_size`）在 xmp 单测里钉 892——长度/版本与基线不符时基线会静默回落默认（模块默认
禁用），由 B10-2 的像素门兜底。

B10-3 演示（`apps/lightamer-cli/src/ashift_demo.rs`）只用 13 个手动 cell、generic 模式
（`mode=0`；commit 把焦距/正交/纵横比清零），走同一 892 B 布局写 XMP 的只有 B10-2 的门，
演示本身不落 XMP。

## 加新模块（以后每移植一波）

在 `apps/lightamer-cli/src/xmp.rs` 给该模块加一个 `DtParamsEncoder`（strongly typed
参数 → darktable LE 字节），`operation()`/`modversion()` 按**官方包版本**
（现 5.6.2，见 `Scripts/oracle.lock` 与 `docs/ORACLE-BASELINE.md` 结论）写，
并在本目录追加布局表 + golden XMP。

## rgbcurve：`dt_iop_rgbcurve_params_t`，modversion 1，516 字节 LE

出自上游 `src/iop/rgbcurve.c` @ 钉点 `0217b5f1d5`（三通道 × 20 节点对，全 4
字节对齐无填充）；`sizeof`/`offsetof` 经 clang 实测（`dt_iop_rgbcurve_node_t`
按上游原文，`gboolean`/枚举按 int；LP64）。

| 偏移 | 字段 | C 类型 | 字节 | g5（默认）/ g6（S 曲线） |
|---|---|---|---:|---|
| 0 | `curve_nodes[0]` | 20 ×（float x, float y） | 160 | 身份×3 / R S 曲线 |
| 160 | `curve_nodes[1]` | 同上 | 160 | 身份 / G S 曲线 |
| 320 | `curve_nodes[2]` | 同上 | 160 | 身份 / B S 曲线 |
| 480 | `curve_num_nodes[3]` | int ×3 | 12 | 2,2,2 / 3,3,3 |
| 492 | `curve_type[3]` | enum（int32）×3 | 12 | 2,2,2 / 0,1,2 |
| 504 | `curve_autoscale` | enum（int32） | 4 | 0 联动 / 1 独立 |
| 508 | `compensate_middle_grey` | gboolean（int32） | 4 | 0 / 1 |
| 512 | `preserve_colors` | enum（int32） | 4 | 1 LUMINANCE / 2 MAX |

- `expected-g5-rgbcurve.xmp`：全默认单条（恒等 ×3，type 2，联动，补偿关，LUMINANCE）。
- `expected-g6-rgbcurve.xmp`：S 曲线单条（三通道三插值各不同、不等距 3 节点，
  独立，补偿开，MAX；覆盖补偿开的 XMP 路径）。

## rgblevels：`dt_iop_rgblevels_params_t`，modversion 1，44 字节 LE

出自上游 `src/iop/rgblevels.c` @ 钉点 `0217b5f1d5`（两开关 + 三通道 ×
`[black, grey, white]` 三元组，全 4 字节对齐无填充）；`sizeof`/`offsetof`
经 clang 实测（枚举按 int；LP64）。

| 偏移 | 字段 | C 类型 | 字节 | g7（默认）/ g8（独立三通道） |
|---|---|---|---:|---|
| 0 | `autoscale` | enum（int32） | 4 | 0 联动 / 1 独立 |
| 4 | `preserve_colors` | enum（int32） | 4 | 1 LUMINANCE / 3 AVERAGE |
| 8 | `levels[0]` | float ×3 | 12 | 0, 0.5, 1 / 0.05, 0.4, 0.95 |
| 20 | `levels[1]` | float ×3 | 12 | 0, 0.5, 1 / 0.1, 0.55, 0.9 |
| 32 | `levels[2]` | float ×3 | 12 | 0, 0.5, 1 / 0, 0.6, 1 |

- `expected-g7-rgblevels.xmp`：全默认单条（三通道 `0/0.5/1`，联动，LUMINANCE）。
- `expected-g8-rgblevels.xmp`：独立三通道单条（三通道三元组各不同，独立，
  AVERAGE；与默认值每字节都不同）。

## tonecurve：`dt_iop_tonecurve_params_t`，modversion 5，520 字节 LE

出自上游 `src/iop/tonecurve.c` @ 钉点 `0217b5f1d5`（三通道 × 20 节点对 +
三计数 + 三类型码 + 联动/预设/unbound/保持色；`sizeof`/`offsetof`
经 clang 实测：通道步幅 160；num 480，types 492，autoscale 504，
preset 508，unbound 512，preserve 516）。

| 偏移 | 字段 | C 类型 | 字节 | g9（默认）/ g10（独立三通道） |
|---|---|---|---:|---|
| ch×160+k×8 | `tonecurve[ch][k]` | float ×2 | 480 | L 2 点恒等 / L 3 点 S 曲线；a/b 3 点恒等 / a 4 点 b 2 点 |
| 480+ch×4 | `tonecurve_nodes[ch]` | int ×3 | 12 | 2,3,3 / 3,4,2 |
| 492+ch×4 | `tonecurve_type[ch]` | int ×3 | 12 | 2,2,2 / 0,1,2 |
| 504 | `tonecurve_autoscale_ab` | enum（int32） | 4 | 3 RGB / 0 独立 |
| 508 | `tonecurve_preset` | int32 | 4 | 0 / 0（只存不用） |
| 512 | `tonecurve_unbound_ab` | int32 | 4 | 1 / 0 |
| 516 | `preserve_colors` | enum（int32） | 4 | 3 AVERAGE / 0 NONE |

- `expected-g9-tonecurve.xmp`：全默认单条（L 两点恒等 + a/b 三点恒等，
  type 2，RGB 联动，unbound 开，AVERAGE）。
- `expected-g10-tonecurve.xmp`：独立三通道单条（三通道三插值各不同，
  独立，unbound 关，NONE；与默认值每字节都不同）。

## blend：`dt_develop_blend_params_t`，version 15，420 字节 LE（B14-0b）

出自上游 `src/develop/blend.h:187-236`（钉子 `0217b5f1d5`；对照架 `blend-params` 条目逐字抽取，
`csrc/blend_params_tu.c` 以 `_Static_assert` 钉死 `sizeof == 420` 与全部 23 个 `offsetof`）。
本批只写裸结构体（无 `dtmf` 尾巴；`blend_blob.c:21-47`）：`mask_mode = 1`（均匀）、
`blend_cst`（模块自己的混合空间）与 `opacity` 可设，其余取 `_default_blendop_params`
（`blend.c:41-64`）——暗房经 `dt_develop_blend_init_blend_parameters`（`blend.c:121-127`）
把 `blend_cst` 写成 `dt_develop_blend_default_module_blend_colorspace` 的结果，
**模板里的 0 从不落地**。读入侧 hex 即裸解码（`exif.cc:4071-4135`），
`gz` 前缀才走压缩分支；基线把 `mask_mode = 1` 的均匀条目就地迁成 flexi（17）再渲染同值。

| 偏移 | 字段 | C 类型 | 说明 |
|---|---|---|---|
| 0 | `mask_mode` | uint32 | 1 = 均匀（`DEVELOP_MASK_ENABLED`） |
| 4 | `blend_cst` | int32 | 2 = `LAB` / 3 = `RGB_DISPLAY`（`workflow=none` 的 RGB 模块）；**0 = `CS_NONE` 会让基线跳过混合**（`blend.c:1244-1275`/`:1344-1365` 落 `default: break;`）|
| 8 | `blend_mode` | uint32 | `0x18` = `NORMAL2`（不钳） |
| 12 | `blend_parameter` | float | 0.0 |
| 16 | `opacity` | float | 0–100（darktable 量纲） |
| 20 | `mask_combine` | uint32 | 0 = `NORM_EXCL` |
| 24 | `mask_id` | int32 | 0 |
| 28 | `blendif` | uint32 | 0 |
| 32 | `feathering_radius` | float | 0.0 |
| 36 | `feathering_guide` | uint32 | 5 = `IN_AFTER_BLUR` |
| 40 | `blur_radius` | float | 0.0 |
| 44 | `contrast` | float | 0.0 |
| 48 | `brightness` | float | 0.0 |
| 52 | `details` | float | 0.0 |
| 56 | `feather_version` | uint32 | 1 |
| 60 | `mask_lock` | uint32 | 0 |
| 64 | `blend_mask_id` | int32 | 0 = `NO_MASKID` |
| 68 | `blendif_parameters[64]` | float×64 | 每通道 `{0.0, 0.0, 1.0, 1.0}` |
| 324 | `blendif_boost_factors[16]` | float×16 | 全 0.0 |
| 388 | `raster_mask_source[20]` | char×20 | 全 0 |
| 408 | `raster_mask_instance` | int32 | 0 |
| 412 | `raster_mask_id` | int32 | -1 = `INVALID_MASKID` |
| 416 | `raster_mask_invert` | int32 | 0 = FALSE |

- `expected-g11-exposure-blend50.xmp`：exposure +1EV 单条 + 均匀 50（
  `BlendParams::uniform(BlendColorspace::RgbDisplay, 50.0)` 生成，偏移 4 = `03000000`，
  B14-0b 整链门用；`emit_xmp_with_blends` 输出与其逐字节相同）。`tonecurve` 侧同型号用
  `BlendColorspace::Lab`（偏移 4 = `02000000`）。

## 成形蒙版（B14-1a）

- `expected-g13-exposure-ellipse.xmp`（B14-1b）：exposure +1EV 单条 + 椭圆蒙版（
  `BlendParams::shaped(BlendColorspace::RgbDisplay, 100.0, 1)` +
  `emit_xmp_with_masks` 的 `MaskGroup { formid: 1, members: [ellipse formid 2,
  center (0.5, 0.5), radius [0.30, 0.18], rotation 30, border 0.05, flags 0] }`；
  逐字节钉）。
- `expected-g12-exposure-circle.xmp`：exposure +1EV 单条 + 圆蒙版（
  `BlendParams::shaped(BlendColorspace::RgbDisplay, 100.0, 1)` +
  `emit_xmp_with_masks` 的 `MaskGroup { formid: 1, members: [circle formid 2,
  center (0.5, 0.5), radius 0.25, border 0.05] }`；B14-1a 逐字节钉）。
- `darktable:masks_history` 行布局（钉子上可收、`mask_gate` 探针实测）：
  - 每条历史可挂一组行，按 `mask_num` = 历史条目号（单条目夹具 = 0）。
  - 组行：`mask_id` = 组的 formid（被 blend blob 的偏移 24 `mask_id` 引用）、
    `mask_type = 4`、`mask_version = 7`、`mask_nb` = 1 + 成员数；`mask_points` =
    240 字节标记（`state = 0x40000` `DT_MASKS_STATE_GROUP_MARKER`，opacity 1.0，
    偏移 172 的 `group_opacity` = 1.0）后接每成员 240 字节组点（formid/parentid/
    state/opacity/零 refinement/空 name/group_opacity/空 preset_note）。
  - 成员行：圆 `mask_type = 1` + 16 字节 `{center[2], radius, border}`；
    渐变 `mask_type = 16` + 28 字节 `{anchor[2], rotation, compression, steepness,
    curvature, state}`（state 1 = linear、2 = sigmoid）；椭圆 `mask_type = 32` + 28 字节
    `{center[2], radius[2], rotation, border, flags}`（flags 0 = equidistant、1 = proportional）。
  - 每行都有 `mask_src`（12 个零字节即可，`exif.cc` 要求该键在场）。
  - 字节布局由对照架 `mask_tu.c` 的 `_Static_assert` 钉死（240 / 172 / 16 / 28）。
