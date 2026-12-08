# B14-1a 报告：画出来的蒙版第一条（circle / gradient 光栅化）

> 结论头：设计评审 `GO / 16 issue`（§3 逐条处置，全部收下）；实现与门见 §4 起。

## 1 实测读数（第 2 节第 1 步；`tests/mask_gate.rs::mask_probe_baseline_reads_the_group`）

夹具：22 MP `5G4A9394-compressed-lossless.DNG`（5760×3840，orientation 1）；
exposure +1 EV 一条历史，`blendop_version=15`，`blendop_params` = 420 字节裸结构
（`mask_mode = 17`、`blend_cst = 3`、`opacity = 100`、`mask_id = 1`）；`darktable:masks_history`
写 flexi 组：组行（`mask_id=1`、`mask_type=4`、`mask_version=7`、`mask_nb=2`，点是
marker + 成员两条 240 字节 `dt_masks_point_group_t`）+ 圆行（`mask_id=2`、`mask_type=1`、
16 字节 `dt_masks_point_circle_t`）；两行 `mask_num=0`（唯一历史条目）。XMP 版本 4。

(a) **基线收**：无 `can't open XMP`、无 `stored blend params rejected`；
(b) `-d pipe` 原文（圆夹具）：

```
      1.5634 process                   CPU [export]         exposure               2600       (0/0)  5760x3840 sc=1.0000 same; IOP_CS_RGB 675MB
      1.6624 blend with form           CPU [export]         exposure               2600       (0/0)  5760x3840 sc=1.0000 same; IOP_CS_RGB, BLEND_CS_RGB_DISPLAY
```

即 `blend with form` + `IOP_CS_RGB, BLEND_CS_RGB_DISPLAY`，无 `BLEND_CS_NONE`；
(c) **正对照**（同一曝光 XMP 不混合 = `emit_xmp` 的 v10 默认；无曝光 = 不给 XMP）：

| 夹具 | mean\|masked−noblend\| | mean\|masked−empty\| | 不透明点 masked−noblend / −empty | 空白点 masked−empty / −noblend |
|---|---|---|---|---|
| 圆（中心 0.5/0.5，r=0.25，b=0.05） | 6572.348 | 1369.491 | 中心 0 / 10615 | 角 (5%,5%) 0 / 6206 |
| 渐变（anchor 0.5/0.5，rotation 0，compression 0.1，sigmoid） | 4196.690 | 3745.149 | 上缘 (50%,1%) 2 / 11472 | 下缘 (50%,99%) 1 / 10255 |

每档都同时不同于两个参照，且不透明点贴「有模块不混合」、空白点贴「无模块」——蒙版
真的按空间切开（不是「两边都没生效也相等」）；
(d) 渐变夹具 (b)(c) 同上表，同样 `blend with form`。

**结论**：钉子上 flexi + `masks_history` 路线可用；`blend_cst` 必写 3（B14-0bF2 的结论
继续成立）。经典路线（`mask_mode = 3`）不必再试。基线运行前后 `defaults export
org.darktable` 逐字节一致；隔离参数同 `blend_gate`（`--configdir/--cachedir/--tmpdir`
+ 空 `XDG_DATA_HOME`、`--threads 1`、16 位 PNG、`workflow=none`、
`chromatic-adaptation=legacy`）。

## 2 设计（评审修订版）

### Q0 跨波三件小事

1. `enabled = false` 且带 `blend: Some` → `skipped`（`SKIP_DISABLED`）、不产 `PipeNode`：
   **已存在** `crates/lightamer-engine/src/render.rs:1907`
   `sort_carries_blend_and_disabled_blend_stays_skipped`（禁用 + blend 的断言在 :1933 起），
   无需新写；报告点名，末轮全套测试为证。
2. `src/common/math.h:432-438` @钉：`dt_fast_hypotf` 是无条件 `sqrtf(x*x + y*y)`，无
   `_DARKTABLE_RELEASE` 两腿；对照架按钉子编（片段 `mask_fast_hypot.inc`）。
3. `apps/lightamer-cli/tests/b140b_probe.rs` 文件头已改为事实（「production writer is
   `xmp::BlendParams`」），只改注释、无行为变化。

### Q1 `MaskSpec` 长什么样

`lightamer-blend`（L1）内纯数据：

```text
BlendSettings { opacity: f32, mask: Option<MaskSpec> }   // mask 缺席零字节（skip_serializing_if）
MaskSpec { shapes: Vec<MaskShapeSettings> }              // 有序 = 折叠序
MaskShapeSettings { shape: Shape, opacity: f32, invert: bool }  // 成员 opacity 0..1、反转
Shape = Circle(CircleShape) | Gradient(GradientShape)     // serde tag="kind", snake_case
CircleShape   { center:[f32;2], radius:f32, border:f32 }
GradientShape { anchor:[f32;2], rotation:f32, compression:f32, steepness:f32, curvature:f32, linear:bool }
```

形状参数 = 输入图归一化坐标（center/anchor 除以宽高，radius/border 除以 `min(w,h)`，
rotation 为度）——上游量纲。B14-1b 的 ellipse/path = 新 `Shape` 变体；B14-1c 的其余
六个 flexi 算子（screen/minimum/product/sum/difference/exclusion，本批只有缺省
maximum = 并集）= `MaskSpec` 加 `#[serde(default)] operator` 字段；每形状反转/
不透明度本批已在模型里。raster 来源**不预留**空字段（栅格蒙版是另一种来源，等栅格
波次以新变体落地；现在加是死字节——偏差 1）。

防线：`MaskSpec::validate()`（`BlendError::MaskInvalid`）——空 shapes 拒、一切 float
有限、radius/border >= 0（`border == 0` 合法：glib `CLAMP` 的 NaN 穿透照 C 宏，见 Q2）、成员
opacity 0..1、compression 不在 validate 钳（渲染按 `fmaxf(c, 0.001f)`，上游同）。
`history` 两处沿用 B14-0 形态：`ModuleInstance::validate` 调它；`canonical_json` 的
非有限门扫进 mask 每个 float。`hash64` 走 `canonical_json` 自动折入；另给
`MaskSpec::hash64`（FNV-1a over shapes 数 + 每形状 kind/opacity/invert/linear +
逐 float `to_bits`）供管线折键——**invert 与 linear 也是折叠输入**。

### Q2 光栅化的接缝与坐标

`lightamer-blend::mask`（L1，纯函数）：

```text
RoiGeometry { x:i32, y:i32, width:i32, height:i32, scale:f32, image_width:u32, image_height:u32 }
trait MaskSpace { fn roi_to_input(&self,p:[f32;2])->[f32;2]; fn input_to_roi(&self,p:[f32;2])->[f32;2]; }
IdentitySpace;   // 链上该模块之前无几何模块时的真实行为
rasterize(spec, roi, space, out:&mut [f32]) -> Result<(), BlendError>
```

`out` 长度必须 = width*height。上游逐行照抄（`masks/circle.c:1151-1374`、
`masks/gradient.c:1238-1386`）。**所有 float 运算次序按 C 左结合**，不化简：

- 公共：`grid = (int)CLAMP((10*scale + 2)/3, 1, 4)`（float 求值后截断）；
  `gw=(w+grid-1)/grid+1`、`gh` 同；`iscale = 1/scale`。
- circle：`center=(cx*wi, cy*hi)`；`mindim=min(wi,hi)`；
  `radius2 = r*mindim*r*mindim`（左结合，非 `(r·mindim)²`）；
  `total=(r+b)*mindim`、`total2=total*total`、`border2=total2-radius2`；
  外轮廓 `roundup((int)MIN(360, 2π·total2), 8)` 点（八路对称展开），每点
  `input_to_roi(center + (total·cos φ, total·sin φ))`；bbox 初值
  `xmin=FLT_MAX, ymin=FLT_MAX, xmax=FLT_MIN, ymax=FLT_MIN`（`f32::MIN_POSITIVE`），
  跳过非 normal 点；
  `bbxm = CLAMP((int)floorf(xmin/iscale - px)/grid - 1, 0, gw-1)`（**先 `/iscale - px`，
  再转 int，再整除 grid，再 -1**），`bbXM` 用 `ceilf` 且 `+2`，y 同；
  `bbw/bbh`；`bbw<=1 || bbh<=1` → 全零。
  网格点 `((grid*i+px)*iscale, (grid*j+py)*iscale)` 经 `roi_to_input`；`l2=(x-centerx)²+
  (y-centery)²`；`f = CLAMP((total2-l2)/border2, 0.0f, 1.0f)`（glib 宏，NaN 穿透）；值 `f*f`。
  双线性只填 `[bbym*grid, endy) × [bbxm*grid, endx)`（`endx=MIN(w,bbXM*grid)`），其余零。
- gradient：`x`/`y` 网格点同上（全幅 `gh×gw`）；`wd=wi, ht=hi`（float）；
  `hwscale = 1/sqrtf(wd*wd + ht*ht)`；`ihwscale = 1/hwscale`（**不重算 hypot**）；
  `v = deg2radf(-rotation)`（`(-rot)*M_PI_F/180`，左结合）；`sinv/cosv`；
  `xoffset = cosv*a0*wd + sinv*a1*ht`；`yoffset = sinv*a0*wd - cosv*a1*ht`；
  `compression = fmaxf(c, 0.001f)`；`normf = 1/compression`；
  `lutmax = (int)ceilf(4*compression*ihwscale)`、`lutsize=2*lutmax+2`；
  `lut[n] = CLAMP(0.5 + 0.5*((linear? normf*d : erff(d/compression))), 0, 1)`，
  `d=(n-lutmax)*hwscale`；`clut = lut + lutmax`。
  每点 `x0=(cosv*x + sinv*y - xoffset)*hwscale`、
  `y0=(sinv*x - cosv*y - yoffset)*hwscale`、`distance = y0 - curvature*x0*x0`；
  `distance <= -4c` → 0；`>= 4c` → 1（两端非严格）；否则
  `lookup(clut, distance*ihwscale)`，其中 `bin0=(int)floorf(i)`、`bin1=bin0+1`、
  `f=i-bin0`、`lut[bin1]*f + lut[bin0]*(1-f)`（**先 bin1 项**）。整幅双线性填充。
- 折叠（本批 = 缺省 maximum）：首形状就地 `v = opacity*(invert?1-raw:raw)`、
  `out = MAX(0, v)`（C 宏比较形）；后续形状各用一个整 ROI scratch（先清零），
  `out = MAX(out, opacity*(invert?1-scratch:scratch))`——scratch 框外为 0，等价上游
  extent 折叠（`_EXTENT_MAXIMUM` 只动框内，框外成员值 0）。多形状首个成员整幅在外
  （全零）也走同一路。
- libm：`sqrtf/cosf/sinf/floorf/ceilf/erff` 走系统 libm。`f32::sqrt/sin/cos/floor/ceil`
  在 unix 就是同名 C 函数（逐位同）；`erff` 无 std 对应 → 独立 `mask_ffi` 模块：
  `#[expect(unsafe_code)]`（workspace `unsafe_code = "deny"`，照
  `lightamer-decode/src/lib.rs:27` 先例）+ `unsafe extern "C" { fn erff(f32)->f32; }`
  + 安全包装（`// SAFETY` 说明），由此 lightamer-blend 依赖 libSystem 的 `erff`
  （macOS-only 项目，可接受）。
- 缺省后处理（羽化/模糊/对比亮度/细节阈值）实读：`_get_post_operations`
  （blend.c:534-590）三个条件在缺省（radius 0、blur 0、contrast/brightness 0）全假 →
  零操作；`_refine_with_detail_mask` 首行 `feqf(level,0)` 早退 → 恒等。无偏离。
- **几何链的已知限制与守卫**：非恒等坐标变换（模块之前有 flip/crop/ashift/lens）归
  B14-3a。本批在 `apply_blend` 里对「`blend.mask` 在席且节点输入 ROI 不是整幅
  scale 1」做 typed 拒（`RenderError::Frame` 说明坐标归 B14-3a）——静默错图不可接受；
  蒙版在几何模块**之前**的链（输入 ROI 仍整幅）照常正确。
- **位精确预演**：设计期用独立原型（同一公式）对逐字 C（同一 TU + 恒等桩）跑 9 组
  （scale {1, 0.5, 0.25}、ROI 偏移、圆全内/部分/全外、渐变 sigmoid/linear/rotation≠0/
  curvature≠0/scale 0.25/全外），`diff` 为 0 行——公式与运算次序已被证。

### Q3 管线怎样接

`apply_blend(node, input, out, geo, image_width, image_height)`：`run_untiled`/
`run_tiled` 各一处（tiled 在拼装后整幅一次），`roi = geo.output`，image 尺寸 =
`req.image.width/height`（`ImageInfo`，`crates/lightamer-iop-traits/src/image.rs`）。
`blend.mask` 为 `Some` 时：整 ROI `Vec<f32>` 光栅化（用完即丢）→ 逐像素
`m = mask[i] * (opacity/100)` → 逐像素混合；`None` 走 B14-0 原路（零新缓冲）。
逐像素混合与均匀共用同一 `mix` 内联函数（RGB / Lab 各一；Lab 仍 scale→lerp→rescale、
`out[3]=m`；`1-m` 每像素算，均匀常量下与旧值逐位同）。缓存键：`mask: Some` 才折
`b"mask"` + `MaskSpec::hash64().to_le_bytes()`；`mask: None` 节点键逐位不变（含
B14-0「只有 opacity」形态，负测）。B14-3a 做完整失效矩阵；本批门要求键随每个形状
字段（含 invert/linear）变。

### Q4 门

1. **对照架逐位门**（`crates/lightamer-pipeline/tests/mask_oracle.rs`，快测）：我方
   `rasterize` 对逐字 `_circle_get_mask_roi` / `_gradient_get_mask_roi`。矩阵：
   scale {1.0, 0.7, 0.5, 0.25}（grid 4/3/2/1）× ROI 偏移 × 形状全内 / 部分在外 /
   全在外；circle 直线态与 `border = 0`；gradient linear + sigmoid、rotation≠0、
   curvature≠0、compression {0.1, 0.0005}（后者走 0.001 钳位）、scale 0.25；
   折叠：单形状 + 多形状（含首个成员整幅在外、成员 invert、成员 opacity≠1）；
   全部采样 `to_bits` 相等。
2. **整链门**（`apps/lightamer-cli/tests/mask_gate.rs`，22 MP，`#[ignore]`）：exposure +1
   带圆 / 带渐变各一档对基线过四硬门；每档带正对照（同 §1(c)：不透明点贴「有模块
   不混合」、空白点贴「无模块」，且均值同时不同于两者）。
3. **引擎路门**：`develop.set` 写进圆蒙版 → `Engine` 导出与探针 PNG 逐字节相同（22 MP）。
4. **黄金**：`expected-g12-exposure-circle.xmp`（exposure +1 + 圆组），逐字节断言。

### Q5 探针与夹具面

- `xmp.rs` 纯追加：`CircleMask`/`GradientMask`/`MaskShape`/`MaskMember`/`MaskGroup`、
  `BlendParams::shaped(cst, opacity, mask_id)`（`mask_id` 新字段，`uniform()` = 0）、
  `mask_type` 常量、`emit_xmp_with_masks`（在 `emit_xmp_with_blends` 输出上只替换空
  `masks_history` 块；既有输出逐字节不变由 g1–g11 黄金作证）。
- `develop-probe`：`--mask-circle CX,CY,R,B` 与
  `--mask-gradient AX,AY,ROT,COMP,CURV,LINEAR`（可重复，按给定顺序成 shapes）；
  **挂接规则**：蒙版挂到 `--blend` 指定的模块，带蒙版旗标时 `--blend` 必须恰好一次，
  否则 usage 错。`ProbeRequest` 加 `mask: Option<MaskSpec>`。
- `develop.set`：顶层 `mask` 键，三态（缺席 = 保持、`null` = 清、对象 = 置）；
  **在 SPECS 里声明**（`ParamKind::Object`，否则 `checked_params` 按未知键拒）；
  只对 `ModuleFlags::BLEND` 模块开放；`mask` 不是参数名（`module.param` 粒不受影响）。
  语义：`mask` 置入且实例无 blend → 以 `opacity = 100` 建 blend；同一命令
  `blend: null` + `mask: {...}` = typed 拒。`blend: {"opacity": N}` 而 `mask` 缺席 =
  **保留已存 mask**（并加回归）。`checked_instance` 用合成实例校验合并后的结果（含
  mask），`merged_settings` 按 patch 合并。
- 形状/成员 JSON：`{"shapes":[{"kind":"circle","center":[..],"radius":..,"border":..,
  "opacity":..,"invert":..}]}`。

### Q6 文档与偏离

- `docs/ORACLE-BASELINE.md` 追加「成形蒙版对照面」一节（§1 读数 + 夹具布局 + 240 字节
  group point 静态钉）。
- `docs/PIPELINE.md` 混合节追加成形蒙版段 + 已知限制（几何链归 B14-3a，`apply_blend`
  的 typed 拒）。
- `fixtures/oracle/README.md` 登记 `masks_history` 行布局（含 `mask_src` 必在场）、
  g12、以及圆/渐变点结构。
- `apps/lightamer-cli/README.md` 探针两个新选项。

偏离：1) raster 来源不预留空字段；2) `mask` 是 `develop.set` 顶层键而非嵌进 `blend`
对象；3) 均匀/成形共用 mix 后 `blend_uniform_*` 源码形状变化（值不变，既有逐位门
复跑证明）；4) `apply_blend` 对几何链上的成形蒙版 typed 拒（B14-3a 前不接受静默错图）。

## 3 设计评审意见 → 处置（`B141A-design-review.log` 首行 `GO / 16 issue`，编号 1:1）

| # | 意见 | 处置 |
|---|---|---|
| 1 | circle bbox 漏 `/iscale - px` 与整除 `/grid ∓`；「恒等」不等于「不做变换」 | 收：Q2 写全 bbox 公式；原型与最终实现照 C 次序（已逐位预演） |
| 2 | `radius2` 必须左结合 | 收：Q2 写明 `r*mindim*r*mindim`（原型即此） |
| 3 | gradient 形状映射缺失 | 收：Q2 补 `x0/y0/xoffset/yoffset/v` 全式 |
| 4 | `compression` 钳位未写、lutmax 可为负 | 收：Q2 写 `fmaxf(c,0.001)`；validate 不钳；矩阵加 0.0005；实测 ihwscale≥1 故 lutmax≥1（报告记） |
| 5 | 表外钳与 lookup 次序要写全 | 收：Q2 写非严格两端 + `lut[bin1]*f + lut[bin0]*(1-f)` |
| 6 | border=0 的 NaN 语义 vs Rust `clamp`/`max` | 收：全部按 C 宏比较形实现（`clip/max_c/min_c`），validate 允许 border=0；矩阵加该行 |
| 7 | 几何链上 `req.image` 与输入 ROI 的关系 | 收：`apply_blend` typed 拒（非整幅 scale 1 即拒），文档化 |
| 8 | 缓存折键要覆盖全部字段 | 收：hash 折 shapes 数/kind/opacity/invert/linear/逐 float；逐字段负测 |
| 9 | `mask` 要在 SPECS 声明；`BlendPatch` 要扩；合成实例会绕过校验 | 收：SPECS + `MaskPatch` + 合并后整体 validate |
| 10 | 只发 opacity 会丢已存 mask | 收：保留 mask + 回归 |
| 11 | oracle 矩阵缺口（grid 3、rotation、钳位、border 0、多形状首外、invert） | 收：Q4 矩阵补齐 |
| 12 | group point 240 字节要编译期钉；`mask_src` 必在场 | 收：TU 静态断言（size/offset）+ README 记 `mask_src` |
| 13 | `unsafe_code = "deny"`，FFI 需 expect + SAFETY | 收：`mask_ffi` 模块照 decode 先例 |
| 14 | 三处事实引用要修 | 收：Q0 全改 |
| 15 | 管线数学/顺序、键不变、roi=output 已核对无问题 | 记 |
| 16 | 门与 22 MP 正对照已核对无问题 | 记 |
## 4 实现（按路径）

| 路径 | 改动 |
|---|---|
| `crates/lightamer-blend/src/mask.rs`（新） | `MaskSpec`/`MaskShapeSettings`/`Shape`/`CircleShape`/`GradientShape`（serde `tag="kind"`）；`validate`/`has_non_finite`/`hash64`；`RoiGeometry`/`MaskSpace`/`IdentitySpace`；`rasterize` + circle/gradient 逐行转写（grid 公式、bbox 的 `/iscale - px` 与整除、`f*f`、双线性表达式与次序、LUT/`erff`、`fmaxf` 0.001 钳位、表外非严格两端、`lut[bin1]*f + lut[bin0]*(1-f)`）；折叠 = 首形状就地 `MAX(0, op·v)`、后续整 ROI scratch 的 `MAX`（C 宏比较形；`clamp_c` = glib `CLAMP`（NaN 穿透，circle 的 ratio 用），`max_c`/`min_c` 手写比较而非 `f32::max`/`clamp`）。 |
| `crates/lightamer-blend/src/mask_ffi.rs`（新） | `#[expect(unsafe_code)]` 模块（照 `lightamer-decode/src/lib.rs:27` 先例）+ `unsafe extern "C" { fn erff(f32)->f32; }` + 带 `// SAFETY` 的安全包装：与对照架同一 libm。 |
| `crates/lightamer-blend/src/lib.rs` | `BlendSettings.mask: Option<MaskSpec>`（`skip_serializing_if`，缺席零字节）；`blend_masked_rgb`/`blend_masked_lab`（逐像素 `m = mask·opacity/100`，与均匀版共用 `mix_{rgb,lab}_pixel`）；`BlendError::MaskInvalid`；re-export `mask` 类型。 |
| `crates/lightamer-history/src/settings.rs` | `ModuleInstance::validate` 调 `MaskSpec::validate`（typed `OutOfRange{param:"mask"}`）；`canonical_json` 的非有限门扫进 mask 每个 float，诊断键也是 `"mask"`（自审 #8）；+3 法。 |
| `crates/lightamer-pipeline/src/render.rs` | `apply_blend(node, input, out, geo, image_width, image_height)`：mask 在席 → 恒等几何守卫（输入 ROI 非整幅 scale 1 → typed 拒，第二道防线）+ 整 ROI 光栅化 + 逐像素混合；`run_untiled`/`run_tiled` 传 `req.image` 尺寸；+2 法（掩模只作用在形状内；ROI 偏移 typed 拒）。 |
| `crates/lightamer-pipeline/src/chain.rs` | **形变守卫（自审 #2）**：带蒙版节点之前（或自身）的模块用两点行为探针查 `distort_transform`——真移动点即 `ChainError::MaskGeometry`（typed，命名形变模块）；rawprepare 的 `DISTORT` 旗但零裁剪恒等不再误伤，lens 无校正时也不误伤；`fakes` 加 `with_distort`；+1 法（形变前可、后拒、自身拒）。 |
| `crates/lightamer-pipeline/src/cache.rs` | 带蒙版节点折 `b"mask"` + `MaskSpec::hash64()`；无蒙版键逐位不变；+1 法（改任一形状字段换键）。 |
| `crates/lightamer-oracle/**` | 纯追加：`extract.sh` `mask` case 14 行（manifest 守卫 389→403）；14 个 `.inc`；`csrc/mask_shim.h`；`csrc/mask_tu.c`（逐字片段 + 恒等桩 + 布局 `_Static_assert` + 两个探针）；`build.rs` 登记；`src/lib.rs` 两个 `probe_mask_*` + `MaskRegion`；README/MANIFEST。 |
| `crates/lightamer-engine/src/develop.rs` | SPECS 两处声明 `mask`（`ParamKind::Object`）；`MaskPatch`（Keep/Clear/Set）+ `parse_mask`（serde + validate，typed `BadParam`）；`checked_instance` 的 BLEND 门与合并后整体 validate；`merged_settings`：mask 置入且无 blend → 建 `opacity = 100` 的 blend；`blend: {"opacity": N}` 而 mask 缺席 → 保留已存 mask；`mask: null` → 只清 mask；+3 法。 |
| `crates/lightamer-engine/src/real.rs` | 三处 `merged_settings` 调用传 `args.mask`（机械）。 |
| `apps/lightamer-cli/src/xmp.rs` | `mask_type` 常量、`CircleMask`/`GradientMask`/`MaskShape`/`MaskMember`/`MaskGroup`、`BlendParams::shaped` + `mask_id` 字段、`emit_xmp_with_masks`（旧写口输出逐字节不变，g1–g11 在证）；+3 法（g12 逐字节、行布局、points 字节）。 |
| `apps/lightamer-cli/src/develop_probe.rs` | `ProbeRequest.mask`；`apply_mask`（蒙版挂唯一 `--blend` 模块；0/多 blend = usage 错）；+1 法。 |
| `apps/lightamer-cli/src/main.rs` | `--mask-circle CX,CY,R,B` / `--mask-gradient AX,AY,ROT,COMP,CURV,LINEAR`（可重复；`Args::values_in_order` 按**命令行原始顺序**成 shapes；`steepness` 固定 1.0）+ 解析器 + usage 两处；+1 法（交错 flag 顺序）。 |
| `apps/lightamer-cli/src/blend_demo.rs` | 机械 `mask: None`。 |
| `apps/lightamer-cli/tests/mask_gate.rs`（新） | 探针（基线接受 + `-d pipe` + 双向正对照）、两形状 22 MP 四硬门、引擎路逐字节。 |
| 既有 gate 测试 ×11 | 机械 `mask: None`（结构体新字段；断言零改；B14-0 的 `blend: None` 先例）。 |
| `docs/ORACLE-BASELINE.md` §19、`docs/PIPELINE.md`、`fixtures/oracle/README.md`、`apps/lightamer-cli/README.md`、`crates/lightamer-oracle/README.md`、`upstream/MANIFEST.md`、`fixtures/oracle/expected-g12-exposure-circle.xmp`（新） | 纯追加。 |

## 5 对照架新增（纯追加）

- `extract.sh` `mask` case 14 行：`mask_circle_roi`（circle.c 1151-1374）、`mask_gradient_lookup`
  （gradient.c 1069-1078）、`mask_gradient_roi`（1238-1386）、`mask_clip`（math.h 75-76）、
  `mask_isnormal`（117-120）、`mask_sqf`（338-343）、`mask_fast_hypot`（432-438）、
  `mask_deg2rad`（842-845）、`mask_gradient_state`（masks.h 177-181）、
  `mask_circle_point`（231-237）、`mask_gradient_point`（289-297）、
  `mask_refinement`（310-319）、`mask_group_point`（325-342）、`mask_roundup`（1844-1850）。
  manifest 总行 389 → 403（脚本守卫同步改）。
- `csrc/mask_shim.h`：只留假 pipe/module/roi/form/glib list 类型、空 OpenMP 宏、
  `dt_print` 空宏、`dt_alloc_align_float`/`dt_free_align`；点结构、refinement、组点、
  渐变 state 枚举全部来自逐字片段。
- `csrc/mask_tu.c`：恒等 `dt_dev_distort_{transform,backtransform}_plus` 桩（前提写在
  头注释：门所用链在蒙版之前无几何模块；22 MP 整链门负责证明）；逐字 `_Static_assert`：
  group point 240、`group_opacity` 偏移 172、`refinement` 16、`name` 44、`preset_note` 176、
  circle 16、gradient 28、refinement 28 —— XMP 写口的 240 字节因此编译期钉死；
  两个非静态探针 wrapper 先整幅清零再带 extent 调逐字函数（= flexi 组首成员 extent 折叠）。
- `build.rs`：`csrc/mask_tu.c` 入 verbatim TU 列表；14 个 `.inc` 入 `UPSTREAM_SOURCES`
  （rerun 跟踪）。`--check` 14/14 OK，`--pincheck` OK。

## 6 门的用例表

### 6.1 对照架逐位门（`crates/lightamer-pipeline/tests/mask_oracle.rs`，3 法，快测）

| 法 | 输入 | 读数 |
|---|---|---|
| `circle_matches_oracle_bitwise` | 圆 7 组：scale {1.0, 0.7, 0.5, 0.25}（grid 4/3/2/1）× ROI 偏移 × 形状贴边；前六组跨羽化带（断言存在 0<v<1 且 extent 非空），末组「全在外」只验 bbox 钳位（两侧全零，见偏差 5）；另 `border = 0` 一组，ROI 的 y 偏移让 y=1920 落在网格节点上，0/0 的 NaN 路径被走到（断言平面里确有 NaN，且 `to_bits` 相等） | 全部采样 `to_bits` 相等；extent 依次 `[0,0,64,48] / [0,0,40,30] / [0,0,16,12] / [0,0,32,24] / [0,0,32,24] / [0,0,16,12] / [0,0,0,0]` |
| `gradient_matches_oracle_bitwise` | sigmoid / linear × rotation {0,30,-70} × curvature {0,0.4,-1} × compression {0.1,0.5,0.0005}（后者走 0.001 钳位）× scale {1.0,0.25,0.5}；ROI 取 1200×800 级（渐变按全图对角线归一，小 ROI 是常数——第一版被"plane is uniform"断言拦下）；断言平面非常数 | 全部采样 `to_bits` 相等 |
| `multi_shape_fold_matches_the_group_expressions` | 两配置、ROI 1200×800：(a) 首成员（圆）整幅在外、无 invert，第二成员渐变 `opacity 0.4 + invert`（只折第二成员；丢掉它会得到零平面）；(b) 两成员都重叠、首成员 `opacity 0.7 + invert`（就地首折 + 后续 max 都走到）；两配置都先断言成员平面有 0<v<1 | 我方折叠 == 用上游组表达式在测试里独立组合的两个单形状 C 输出（逐位） |

### 6.2 整链门 / 引擎门（22 MP，`#[ignore]`，`apps/lightamer-cli/tests/mask_gate.rs`）

| 法 | 输入 | 期望/读数 |
|---|---|---|
| `mask_probe_baseline_reads_the_group` | 探针（§1） | 基线收、`blend with form` + `IOP_CS_RGB, BLEND_CS_RGB_DISPLAY`、双向正对照（§1 表） |
| `mask_shapes_match_baseline` | exposure +1 EV，圆 / 渐变各一档，我方探针对基线 | 四硬门 + 最佳偏移（读数见 §8） |
| `mask_engine_export_matches_probe` | `develop.set` 写圆蒙版 + blend 100 → `Engine` 导出 vs 探针 PNG | 逐字节相同（22 MP） |

### 6.3 黄金

g12 `expected-g12-exposure-circle.xmp`（exposure +1 + 圆组）逐字节断言；g1–g11 全绿（写口未动）。

## 7 「产品代码改动 → 改坏会红的测试」对照表

| 改动 | 改坏会红的测试 |
|---|---|
| `BlendSettings.mask` serde 缺席零字节 | history `absent_mask_writes_no_bytes_and_present_mask_round_trips` + 既有 `absent_blend_writes_no_bytes` |
| `MaskSpec::validate`（空/非有限/负半径/零尺寸/成员 opacity） | blend `validate_refuses_unrenderable_masks`、history `validate_rejects_unrenderable_mask`、engine `set_refuses_malformed_mask` |
| `canonical_json` mask 非有限门 | history `non_finite_mask_refuses_instead_of_mangling` |
| `MaskSpec::hash64` 全字段 | blend `hash_tracks_every_rendered_field`、cache `mask_key_tracks_every_shape_field` |
| circle 光栅化（grid/bbox/falloff/双线性次序） | `mask_oracle::circle_matches_oracle_bitwise`（逐位） |
| gradient 光栅化（LUT/lookup/表外钳/compression 钳位） | `mask_oracle::gradient_matches_oracle_bitwise`（逐位） |
| 折叠（首形状/后续、invert、opacity） | `mask_oracle::multi_shape_fold_matches_the_group_expressions` + pipeline `blended_mask_applies_only_inside_the_shape` |
| `mix_{rgb,lab}_pixel`（系数/次序/alpha） | blend 4 法（含逐位端点）+ 既有 `blend_oracle` 逐位门（复跑） |
| `blend_masked_*`（m = mask·opacity、长度校验） | blend `masked_blend_uses_the_per_pixel_mask` / `masked_endpoint_planes_match_the_uniform_face` / `masked_blend_refuses_a_short_mask` |
| `apply_blend` mask 分支 + 几何守卫 | pipeline `blended_mask_applies_only_inside_the_shape` / `apply_blend_refuses_a_mask_off_the_identity_geometry` + 22 MP 整链门 |
| 缓存折键 | `mask_key_tracks_every_shape_field` + 既有 `blend_opacity_rekeys…`（无蒙版键不变） |
| `develop.set` SPECS/mask 解析/合并语义 | engine `set_stores_and_clears_the_drawn_mask` / `set_refuses_mask_without_the_flag` / `set_refuses_malformed_mask` |
| `ProbeRequest.mask` + `apply_mask` | `apply_mask_hangs_on_the_single_blend`（+ 既有 gate 的机械字段） |
| XMP 写口（shaped/mask 行/points） | `g12_matches_golden_byte_for_byte` / `masks_history_rows_carry_the_group_then_its_member` + 既有 g1–g11 |
| `mask_tu.c` 片段/静态断言/恒等桩 | `mask_oracle` 3 法 + `extract.sh mask --check`（改字节即红） |

## 8 全套校验命令与结果（2026-12-09，最终代码态：自审 9 条处置之后）

| # | 命令 | 结果 |
|---|---|---|
| 1 | `Scripts/machine-guard.sh` | 多次 `GUARD PASS`；读数见下「22 MP 门的状态」 |
| 2 | `CI=1 cargo fmt --all --check` | 0 diff |
| 3 | `CI=1 cargo build --workspace --all-targets --locked` | exit 0，零 warning / error / duplicate / linker 行（全输出按关键词过滤） |
| 4 | `CI=1 cargo clippy --workspace --all-targets --locked -- -D warnings -D clippy::perf -D clippy::indexing_slicing -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic -D clippy::todo -D clippy::unimplemented` | 0 warning / 0 error |
| 5 | `CI=1 Scripts/rust-test.sh` | **1495 passed / 0 failed / 56 ignored**（基线 1472/0/53 → +23/+3）；新增非 ignore 测试函数 23 个（blend 6、history 3、pipeline 4、mask_oracle 3、engine 3、cli lib 4、cli bin 1 —— 相加 24，与净增 23 差 1 属基线读数归属，以实跑为准）；182 条 `test result`、153 条 `Running`、30 个文档测试组；日志零 warning/error 汇总行 |
| 6 | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` | exit 0，31 crate |
| 7 | `cargo xtask layers` / `check-order-sync --upstream …/refs/dt-master` / `check-no-iop-names` / `check-ashift-manual` / `check-oracle-symbols` | 全 OK：31 crates / 97 模块 / 97 名 4 根干净 / 13 字段 / 3 archives 461 符号（+2 蒙版探针）无重复 |
| 8 | `cargo deny check` | `advisories ok, bans ok, licenses ok, sources ok` |
| 9 | `CI=1 Scripts/rust-budget.sh` | overall PASS（`target/` 17765MB ≤ 20GB；ui 重建 83s ≤180s，advisory UNRELIABLE = swap 8873MB/load1 1.60 环境噪声） |
| 10 | `extract.sh mask --check` / `blend --check` / `blend-params --check` / `--pincheck` | 14/14、3/3、5/5 OK；PINCHECK OK |
| 11 | `Cargo.lock` | `git diff` 为空（零改动） |

### 22 MP 门的状态（时间线与读数）

- **03:36**（起跑探针时）`machine-guard` free=62%：`mask_probe_baseline_reads_the_group` **PASS**，
  读数 = §1 表（此读数在 05:15 复跑逐字相同）。
- **05:15** free=55%（恰好在线）：三法全跑。探针 PASS（读数与 §1 逐字相同）；另两法 FAILED，
  原因不是读数而是**几何守卫误伤 `rawprepare`**（它带 `DISTORT` 旗、零裁剪时恒等；自审 #2 定性，
  已改为行为探针，见 §12）。夹具/断言本身已就位。
- **05:22–05:26**（修复之后）读数 52% → 54% → 52%，低于 55% 线：`mask_shapes_match_baseline`
  与 `mask_engine_export_matches_probe` **未重跑**——按「不满足就如实写未跑 + 读数、不循环重试」
  执行。两条门为 `#[ignore]`（全套忽略数 +3 即它们），命令与断言在 `tests/mask_gate.rs`；
  探针已证明基线接受夹具并按形状混合，我方光栅化由逐位门对逐字 C 全采样相等——缺的只是
  这一档跨实现整链的四硬门读数，挂塔台收割时补跑（§13）。

## 9 偏差

1. **raster 四字段不预留**：栅格蒙版是另一种来源，等栅格波次以新变体落地；现在加空字段是死字节。
2. **`mask` 是 `develop.set` 顶层键**（不与 `blend` 同对象）：`blend` 的「恰好一个 opacity 字段」校验不动；
   `mask` 置入且无 blend → 以 `opacity = 100` 建 blend（文档化）；`blend: {"opacity": N}` + mask 缺席 → 保留已存 mask。
3. **均匀/成形共用 mix 函数**：`blend_uniform_*` 的源码形状变化（每像素算 `1-m`，值逐位不变），
   既有 `blend_oracle` 逐位门复跑为证。
4. **成形蒙版在非恒等几何上的 typed 拒**：主守卫在 `build_chain`（对前序/自身模块的
   `distort_transform` 做两点行为探针，`ChainError::MaskGeometry`），`apply_blend` 的
   「输入 ROI 非整幅 scale 1」守卫保留为第二道；B14-3a 之前不接受静默错图（设计评审 7 + 自审 2）。
5. **oracle 渐变矩阵的 ROI 取大**：渐变距离按全图对角线归一，小 ROI 几乎常数；第一版矩阵被
   "the plane is uniform" 断言拦下后改为 1200×800 级/全帧 0.25 倍缩放（评审 11 的矩阵补齐）。
   「anchor 出画面」一例改为 rotated-curved-full（rotation≠0 + curvature≠0 的整帧扫描），因为
   出画面的 anchor 令整片为 0，正好是任务书警告的「两边都没生效也相等」假门。
6. **既有 gate 测试机械加 `mask: None`**：`ProbeRequest` 新增字段的编译要求，断言/输入零改
   （B14-0 的 45 处 `blend: None` 先例）；`blend_gate.rs`/`b140b_probe.rs` 的断言未动。
7. **circle/gradient/refinement/组点结构体从 shim 改为逐字片段**：评审 12 要求 240 字节编译期钉死，
   顺带把 16/28 字节的点结构与渐变 state 枚举也逐字化。
8. **`BlendError::MaskInvalid` 一个变体覆盖全部 mask 不可渲染态**（空/非有限/负半径/零尺寸/
   成员 opacity 域外），`Display` 手写，不引 `thiserror`。

## 10 挂账

- **B14-1b**：ellipse + path（新 `Shape` 变体；模型与折叠已可纯追加）。
- **B14-1c**：其余六个 fold 算子（`MaskSpec` 加 `#[serde(default)] operator`）、每形状
  反转/不透明度暴露到面板。
- **B14-3a**：非恒等坐标（flip/crop/ashift/lens 之前/之后的模块）、完整「改任一蒙版参数只失效
  该节点及下游」矩阵、ROI/分块接缝与缩放 ROI 的蒙版、降采样预览容差。
- **B14-2**：12 混合模式（行函数 + 设置面）。
- 蒙版 overlay/显示（gamma 覆层、指示色 alpha）归 C-6 / 界面波（B14 预检已改去向）。
- raster 蒙版来源（另一模块的 raster mask）与 B14A。

## 11 风险

- `erff` 走 libSystem（macOS-only 项目可接受）；换 libm/CRT 时逐位门先红，与 rgbcurve 先例同理。
- 渐变在 **grid = 1 的整帧 ROI**（scale 0.25）要分配 `2·gw·gh` floats ≈ 176 MB @22 MP；
  当前管线只在 scale 1（grid 4，≈11 MB）渲染，预览缩放路径接上时要复核内存（B14-3a 一并）。
- 几何守卫是「行为探针 + ROI」两道：行为探针按两个非对称点判定，理论上存在「这两点恰好不动」
  的病态形变（例如绕两点中点的 360° 旋转）；`apply_blend` 的 ROI 守卫挡不住 ROI 不变的形态，
  这是已知的保守性缺口，B14-3a 接真变换后整体撤掉。缩放 ROI 的预览渲染会先被 ROI 守卫拒
  （不是错图），同样归 B14-3a。
- 蒙版 C 宏语义（`MAX`/`CLAMP` 对 NaN 的比较穿透）逐字实现并在逐位门覆盖；改动这两处
  helper 会先红在 `border-zero` 例上（该例断言平面确有 NaN）。
- 既有 gate 的 `mask: None` 是机械 diff，若有 lane 同时在改这些文件需注意重基。

## 12 自审处置（`B141A-review.log` 首行 `FAIL / 2 error + 7 minor`，编号 1:1）

| # | 意见 | 处置 |
|---|---|---|
| 1 | [error] circle 的 ratio 钳位用 `CLIP`（NaN→0），上游是 glib `CLAMP`（NaN 穿透）；`border = 0` 时网格点恰好落在圆环上是 0/0 | **收**：改 `clamp_c`（glib 比较形）；border-zero 用例的 ROI y 偏移改为让 y=1920 落在网格节点，并断言平面确有 NaN 且两侧 `to_bits` 相等（NaN 位相同，逐位门复绿）。设计/报告原文的 `CLIP` 说法一并更正 |
| 2 | [error] 几何守卫只认 ROI，`lens`（ROI 恒等但 `distort_transform` 非恒等）会静默错图 | **收**：改为**行为探针**——`build_chain` 对带蒙版节点之前（及自身）的模块用两个非对称点调 `distort_transform`，真移动点即 `ChainError::MaskGeometry`（typed）。rawprepare 的 `DISTORT` 旗不再误伤、lens 无校正也不误伤；`apply_blend` 的 ROI 守卫保留为第二道；+1 法（形变前可 / 后拒 / 自身拒） |
| 3 | [minor] 折叠门对后续成员鉴别力弱（首成员 invert + 全在外 ⇒ 期望恒 0.7） | **收**：拆两配置（全在外首成员 + 第二成员 invert；两成员重叠 + 首成员 invert），并断言成员平面存在 0<v<1；丢后续成员/漏 invert 即红 |
| 4 | [minor] 圆的 `outside` 用例两侧全零 | **收**：明确它只验 bbox 钳位（报告 §6.1 已改 wording），不再声称跨羽化带；其余六组均有中间值断言 |
| 5 | [minor] 报告 §12 引用缺失、§8 位置、计数笔误 | **收**：补本节；§8 移回 §9 前；新增数按实跑（净增 23） |
| 6 | [minor] 探针 shapes 顺序是「先 circle 后 gradient」，与文档不符 | **收**：`Args::values_in_order` 按命令行原始顺序，+1 法（交错 flag 顺序断言） |
| 7 | [minor] `mask_gate` 渲染计数说明不准 | **收**：头注释与三个 `#[ignore]` 文案按实（探针 4 张基线；形状 2+2；引擎 1+2+1） |
| 8 | [minor] 非有限 mask 报的 param 键是 `blend.opacity` | **收**：改 `param: "mask"`，与 `validate` 分支一致 |
| 9 | [minor] 22 MP 读数无落盘证据 | **部分收**：22 MP 门在 05:15 实跑过（free=55%），自审后修复的版本因读数 52–54% 未重跑；§8 记录完整时间线与读数，读数以测试输出自证（许可路径不含 evidence 目录） |

自审的反向对照两条已复核：`f*f` 去掉后 `circle_matches_oracle_bitwise` 红（像素位值不同）；
hash 删 `invert` 折入后 `mask_key_tracks_every_shape_field` 红。自审按字节备份还原了
`mask.rs`，其后我方继续修改（#1 的 `clamp_c` 与 #3 的门改造）使当前文件与自审快照不同；
处置后上述门全部复跑为绿。


## 13 验收清单

- [x] 实测读数（a–d）与正对照数字（§1）
- [x] 设计评审 `GO / 16 issue`，逐条处置（§3）
- [x] `MaskSpec` + 校验 + hash + serde（blend/history 两层门）
- [x] 对照架纯追加（14 片段，`--check`/`--pincheck` 绿，布局静态断言）
- [x] circle / gradient 逐位门（含 fold 组合门）
- [x] 管线接缝 + 缓存键 + 引擎路由（单测绿）
- [x] 探针选项 + XMP 写口 + g12 黄金
- [x] 文档纯追加
- [ ] 22 MP 整链门 / 引擎门：探针已跑（62%/55% 读数，PASS）；两条像素门在自审修复后读数 52–54%，按内存线未重跑（§8 时间线），命令与断言就位，挂收割补跑
- [x] 独立自审 `FAIL / 2 error + 7 minor`，9 条全处置（§12）；反向对照两条已复核

