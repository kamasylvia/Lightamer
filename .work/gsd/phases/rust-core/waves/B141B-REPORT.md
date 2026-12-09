# B14-1b 报告：ellipse 形状（模型 + 逐行转写 + 逐位门 + 22 MP 门 + 探针/XMP 写口）

> 结论头：**实现完成**。ellipse 的模型、逐行转写（ROI 路：不交换长短轴、`M_PI` 走 double、
> `CLIP` NaN→0）、对照架四片段（`mask` 20 片段 / manifest 409）与两道逐位门全绿；全套
> **1510 / 0 / 59**（基线 1500 + 10 个非忽略 + 2 个忽略），静态门与 `Cargo.lock` 全绿。
> **22 MP 四道既有门 + 两道新门未跑**：内存线 55% 在本 lane 时段未达到（连续读数 47–49%，
> 见 §8），按红线 9 如实记录；命令与断言就位待塔台补跑。

## 1 设计（Q1–Q5；设计评审见 §2）

### Q1 模型（纯追加）

```rust
pub struct EllipseShape {
    pub center: [f32; 2],   // 未裁剪宽高的分数
    pub radius: [f32; 2],   // MAX 半径的单位 = MIN(未裁剪宽, 高)
    pub rotation: f32,      // 度；ROI 路直接用，不减 90
    pub border: f32,        // 同一单位
    pub proportional: bool, // DT_MASKS_ELLIPSE_PROPORTIONAL，缺省 false
}
```

- `Shape::Ellipse(EllipseShape)`，serde 仍是 `tag = "kind"`（`"ellipse"`）；`proportional` 加
  `#[serde(default)]`（旧 JSON 不会出现这个形状，缺省只为手写 JSON 宽容）。
- `Shape::tag()` = 2；`for_each_float` 列全六个 float（center x/y、radius x/y、rotation、border）。
- `hash64`：在 `for_each_float` 之后按形状折布尔位——gradient 折 `linear`，ellipse 折
  `proportional`（match 两臂，其它形状不折）。漏折 = 改标志不换缓存键。
- `validate`：`radius[0] < 0 || radius[1] < 0 || border < 0` → `MaskInvalid`；再镜像 circle 的
  退化尺寸规则——两个轴的 `total`（等距 `r + border`、成比例 `r * (1 + border)`）**同时**
  `<= 0` 才拒（单轴退化 = 有外沿点的线段，可渲染；零半径 + border > 0 的等距 = 合法圆盘）。
  这条把 circle 的 `radius + border <= 0` 推广到两轴，评审第 3 条点名的口径不对称随之消掉。
  退化尺寸若漏进 `rasterize`：`l = 0` → `ellpts = 0`，本机 arm64（fcvtzs）与 Rust `as i32`
  同样饱和，`bbxm` 钳到 `gw - 1`；`gw >= 3` 时 `bbw <= 1` 早退，`gw <= 3` 时走
  `radius2/total2 = 0/0` → `CLIP(NaN) = 0` 的路径，两条路都给全零平面——于是「拒绝」只是
  省掉无意义形状，不是安全前提。
- 旧快照逐字节不变：既有两个形状的 tag / 折序不动；新增 `mask.rs` 测试对固定圆
  （center 0.5/0.5、r 0.2、b 0.05、opacity 1）钉住 `hash64 == 0xa3bc09d7b0977e4a`
  （改前实算值），任何折序改动即红。

### Q2 转写（`_ellipse_get_mask_roi` + `_fill_mask`，逐行）

- 归一化尺寸 = `roi.image_width / image_height`（未裁剪），
  `center = center[i] * (wi, hi)`、`radius = radius[i] * MIN(wi, hi)`，
  `MIN`、`CLAMP`、`MAX` 走 `min_c` / `clamp_i` / `max_c`（C 宏比较形）。
- `total[k] = (proportional ? radius[k] * (1 + border) : radius[k] + border) * MIN(wi, hi)`。
  `a = radius[0]`、`b = radius[1]`、`ta = total[0]`、`tb = total[1]`——**ROI 路不交换长短轴，
  角度不减 90**（只有非 ROI 的 `_ellipse_get_mask` 交换）。
- `alpha = deg2radf(rotation)` = `(rotation * PI) / 180.0f` 的 float 左结合；`cosf/sinf` 走
  `f32::cos/sin`（与 circle 轮廓同一 libm 路径）。
- 轮廓点数：`lambda = (ta - tb) / (ta + tb)`（float）；`frac = (3λ²) / (10 + sqrtf(4 - 3λ²))`；
  **`l = (M_PI * (ta + tb) * (1.0f + frac)) as i32`**——`M_PI` 是 double，`(ta+tb)` 与
  `(1.0f + frac)` 先在 float 里算完再提升为 double（C 的左结合），最后截断；`ellpts = min(360, l)`。
- 轮廓：`phi = (DT_2PI_F * n) / ellpts`（float），
  `x = cx + ta*cosa*cosp - tb*sina*sinp`、`y = cy + ta*sina*cosp + tb*cosa*sinp`，
  每点经 `space.input_to_roi`（= `distort_transform_plus`，减装载器裁剪；归一化在输入架，
  变换在轮廓点之后）。
- 包围盒：先丢 `!(x.is_normal() && y.is_normal())` 的点；
  `bbxm = clamp_i((xmin/iscale - px).floor() as i32 / grid - 1, 0, gw-1)`——**floor → 截断 →
  int 除 grid → 减 1 → CLAMP**（顺序错一位包围盒就变）；`bbXM` 用 `ceil` + 2；y 同。
  `bbw = bbXM - bbxm + 1`；`bbw <= 1 || bbh <= 1` → 空（out 保持清好的零）。
- 网格点：`(grid*i + px) * iscale`，经 `space.roi_to_input`（= `distort_backtransform_plus`，加
  回裁剪），与 circle 同式。
- 值函数（`_fill_mask`，`out_scale = 1`）：`x = p - [cx,cy]`、`l2 = x*x + y*y`、`l = sqrtf(l2)`、
  `x_norm = if l != 0 { x/l } else { 0 }`、`y_norm = if l != 0 { y/l } else { 1 }`（NaN 在 C 里
  为真，Rust 用 `l != 0.0` 同义）；旋转投影 → `cosv2/sinv2`；
  `radius2 = a2*b2 / (a2*sinv2 + b2*cosv2)`、`total2 = ta2*tb2 / (ta2*sinv2 + tb2*cosv2)`；
  `ratio = (total2 - l2) / (total2 - radius2)`；**`f = clip_c(ratio)`**；值 `f * f`。
- `clip_c` = 上游 `CLIP`（`math.h:75-76`）的显式比较形：
  `if x >= 0 { if x <= 1 { x } else { 1 } } else { 0 }` → **NaN → 0**。
  **不复用 `clamp_c`**（glib CLAMP 让 NaN 穿透，circle 的比值要那个语义）。
- 双线性：`p0*(g-ii)*(g-jj) + p1*ii*(g-jj) + p2*(g-ii)*jj + p3*ii*jj`，权重先乘后加，
  **最后除以 `(grid*grid) as f32`**；索引 `mindex = mj*bbw + mi`，右下邻居 `+ bbw + 1`；
  列步进 `(mindex+bbw)`；起点 `bbxm*grid` / `bbym*grid`，终点
  **`endx = MIN(w, bbXM*grid)` / `endy = MIN(h, bbYM*grid)`**（照 circle 的现成写法，别按 bbox
  填满——网格点数组只到 `bbXM/bbYM`，越界即 panic）。
- 包围盒初值 `xmin/ymin = FLT_MAX = f32::MAX`、`xmax/ymax = FLT_MIN = f32::MIN_POSITIVE`
  （最小正规格化数，不是 `f32::MIN`），照 circle 现有写法。
- 值函数的旋转矩阵是 **`x_rot = x_norm*cos + y_norm*sin`、`y_rot = -x_norm*sin + y_norm*cos`**
  （绕 −alpha，教科书式差一个符号）；`-x_norm * sin_alpha` 按 C 的 `(-x_norm) * sin` 解析。
- `3.0f * lambda * lambda` 按 C 的左结合写（`(3.0f * lambda) * lambda`）；它只进 `l`，
  1 ulp 差异可能截到同一整数，因此**门抓不到，只能靠照抄**。

### Q3 管线（预期零生产改动）

`rasterize_shape` 加一臂即分发；`hash64`/serde/`develop.set` 路由自动跟上。补测试：

- `mask.rs`：`validate` 拒负 radius[0]/radius[1]/border；hash 覆盖 ellipse 六个 float +
  `proportional`（改任一必换 hash），并钉住旧圆的 hash 常量。
- `cache.rs`：`mask_key_tracks_every_shape_field` 的 spec 加一个 ellipse 成员，变体覆盖
  `proportional` / `radius[0]` / `radius[1]` / `rotation` / `border`，逐项必换键；
  「无蒙版键逐位不变」由既有断言继续守。
- `engine/develop.rs`：`develop.set` 存一个 ellipse 蒙版并读回（形状字段与 `proportional`
  一致），再 `mask: null` 清掉。
- **新变体强制触达的两处分发（评审第 8 条）**：`apps/lightamer-cli/src/main.rs` 单测里的
  `match member.shape { Circle, Gradient }` 穷举（编译期）与 `mask_opt` 的 wanted 表 + 兜底
  分支（运行期——只进表不进分支会被当 gradient 解析）。两处都写进实现清单与「改坏会红」表。

### Q4 门

**对照架（纯追加）**：`mask_ellipse_flags.inc`（`masks.h:200-204`）、`mask_ellipse_point.inc`
（`masks.h:240-247`）、`mask_ellipse_fill.inc`（`ellipse.c:1472-1537`——**实读纠正**：1535 是
`for` 的右括号、1536 才是函数右括号；按既有片段惯例含尾随空行 1537）、
`mask_ellipse_roi.inc`（`ellipse.c:1790-1998`，1997 = 函数右括号、1998 = 空行）；manifest
405 → 409（**`extract.sh` 的 `--pins`/`--pincheck` total-guard 两处字面量 `405` 同批改 409**）；
`mask` 条目 16 → 20；
`build.rs` 登记；`mask_tu.c` 加 `_Static_assert(sizeof(dt_masks_point_ellipse_t) == 28)` 与
`offsetof(..., flags) == 24`，加 `run_ellipse`（先整幅清零、带 extent 调逐字函数、照
`run_circle` 搭同一套 rawprepare 桩栈）与 `oracle_mask_ellipse_roi`；`src/lib.rs` 加
`probe_mask_ellipse_roi(center, radius, rotation, border, proportional, region, buffer)`；
README/MANIFEST 追加。`M_PI` 由 `<math.h>` 提供（本机 `cc -std=c11` 实测可用，值 =
`std::f64::consts::PI`），不新增 shim 定义。

**`ellipse_matches_oracle_bitwise`（有效区尺寸、crop 0）**：窗口由几何 helper 算（沿长轴的
硬半径与 total 中点，convert 到 ROI 像素 = 输入像素 × scale，减半窗），覆盖：

1. scale {1.0, 0.7, 0.5, 0.25}（grid {4,3,2,1}），`radius [0.25, 0.15]`、rotation 0、border 0.05；
2. rotation 30、`radius [0.25, 0.15]`（radius0 > radius1）；
3. rotation −75、`radius [0.15, 0.25]`（radius0 < radius1：不交换长短轴的判别例）；
4. rotation 0、成比例 flags、`radius [0.18, 0.30]`、border 0.05；
5. 非 4 对齐的 ROI 偏移（helper 窗口再 +3 px）；
6. 部分在外：center `[0.0, 0.0]`、`radius [0.01, 0.01]`、border 0.01、窗口 (0,0,64,48)（轮廓有负坐标）；
7. 全在外：center `[-1.0, 0.2]`、`radius [0.1, 0.05]`（只比位，两边零平面；不断言 extent/羽化）；
8. `border = 0` 且 `radius [0.25, 0.25]`、rotation 0、窗口 (3820,1888,64,48)：grid 4 的节点
   (3840,1920) 恰在边上 → `0/0` → CLIP → **0**；断言对照架该节点邻域无 NaN 且逐位相等。

除 7 外每例断言窗口内存在 `0 < v < 1`（两边都常数时「相等」没有鉴别力），且**对照架侧**返回的
extent 非空（`rasterize` 不返回 extent，这一半只核 C 探针）。全部采样 `to_bits` 相等。

**`cropped_ellipse_matches_oracle_bitwise`（未裁剪 ≠ 区域尺寸、裁剪 ≠ 0）**：

- 22 MP DNG 帧：`roi_uncropped(...)` + `region_with_crop(..., [140, 96])` + `CropSpace`，形状 =
  (E1) 的椭圆；窗口 = (E1) 带中点 ROI (3932, 2521) 附近三档（scale 1 的 (3900,2496,64,48)、
  scale 0.5 的 (1950,1245,32,24)、scale 0.25 的 (975,622,16,12)）。每档逐位相等 + 窗内羽化非空；
  正对照 = 同窗口改有效区尺寸 5760×3840 + crop 0 + `IdentitySpace`（两边各自对对照架比过），
  `assert_shift_matters` 要求逐位不同。
- 裁剪 0 但未裁剪 ≠ 有效区（A7R5 形状：9728×6656、有效区 9568×6376、crop 0）：形状
  **`radius [0.25, 0.25]`、rotation 0、border 0.05**（评审第 13 条：border 太小两边都在带外，
  会双零），窗口由 helper 对 9728×6656 算（羽化中点 x = (1664 + 0.30×6656)/2 + 4864 ≈ 6694，
  取 (6662,3304,64,48)）；正确帧窗内羽化非空。正对照 = 同窗口改 9568×6376 归一（中心
  (4784,3188)、total 1912.8）——两边各自对对照架比过，`assert_shift_matters` 要求逐位不同。

**`border = 0` 的 CLIP 判别**：见上第 8 例；报告里写「若换成 NaN 穿透的 `clamp_c`，该节点会
产出 NaN 并扩散到相邻插值像素（to_bits 不同）」，并在自审前做一次临时改 helper 的实测。

**整链门 `ellipse_matches_baseline`（22 MP，`#[ignore]`）**：先在 DNG22 上渲一次「无模块」
（empty）与一次「曝光 +1 不混合」（noblend）作参照，再对两档 ellipse 各跑 probe + 基线
XMP（`masked_entries` 同款），四硬门 + `blend with form`/`IOP_CS_RGB, BLEND_CS_RGB_DISPLAY`
断言，并做区域正对照：

- (E1) 等距：center `[0.5, 0.5]`、radius `[0.30, 0.18]`、rotation 30、border 0.05；
  不透明点 = 输出 (2820, 1879)（= 未裁剪中心 (2960,1975) 减裁剪 (140,96)）；空白点 = (100,100)
  （距中心 ~3250 px > 最大外沿 1382.5 px）。
- (E2) 成比例：radius `[0.18, 0.30]`、rotation −20、border 0.05；同中心点；同空白点
  （最大外沿 1244.25 px < 3249 px）。
- 断言：不透明点 masked-vs-noblend ≤ 2、空白点 masked-vs-empty ≤ 2；
  masked-vs-empty（中心）> 100、masked-vs-noblend（空白）> 100；mean 差值同时 > 100。
  **读的是基线那张 masked PNG**（`work/dt-{name}.png`）对基线 empty/noblend，不是我方 probe
  （跨实现 2 LSB 会把 >100 断言变成假阳性）。

**引擎路门 `mask_engine_ellipse_export_matches_probe`（22 MP，`#[ignore]`）**：`develop.set`
写 (E1) 的 ellipse 蒙版（JSON `{"kind":"ellipse",...}`），`render.request` 导出 PNG 与
`develop-probe` 的同一 spec PNG 逐字节相同；prefs 前后对。

**黄金 g13**：exposure +1 + (E1) 的 XMP（`emit_xmp_with_masks`），逐字节；g1–g12 不动。

**像素门没过的判别顺序**（红线 13）：只用基线渲 (E1) 的 XMP，取 `-d pipe` blend 行 + 中心/
长轴端/短轴端/四角/裁剪偏移侧的读数，对照我方探针同点，先分「夹具没被吃 / 坐标架 / 逐位」。

### Q5 探针与 XMP 写口

- `xmp.rs`：`mask_type::ELLIPSE = 1 << 5`；`EllipseMask { center, radius, rotation, border,
  proportional }` 的 `encode_le` = 28 字节小端（center 8 + radius 8 + rotation 4 + border 4 +
  flags 4，flags = 0/1）；`MaskShape::Ellipse`（`type_bits` = 32、`points_le`）。成员循环自动
  跟上；既有输出（g1–g12）逐字节不变。
- `develop-probe --mask-ellipse CX,CY,RX,RY,ROT,B,PROP`（可重复，`PROP` = 0/1），进
  `values_in_order` 旗标表保持命令行顺序；`parse_mask_ellipse` 单测（含 interleave 顺序）。
- JSON 形状 `{"kind":"ellipse","center":[..],"radius":[..],"rotation":..,"border":..,
  "proportional":..}`（serde 自动）。
- `apps/lightamer-cli/README.md`、`fixtures/oracle/README.md` 各加一行；`docs/PIPELINE.md`
  成形蒙版段加 ellipse 一句；`docs/ORACLE-BASELINE.md` 追加 §21。

## 2 设计评审（`B141B-design-review.log` 首行 `GO / 16 issue`，编号 1:1）

| # | 意见 | 处置 |
|---|---|---|
| 1 | 量纲/字段无问题；`radius` 注释措辞 | 记；注释改「按 MIN(未裁剪宽, 高) 归一」 |
| 2 | tag/for_each_float/hash 覆盖无问题；旧圆常量手算复核一致 | 记（常量按计划落测试） |
| 3 | `validate` 与 circle 口径不对称（零尺寸 ellipse 被接受） | 收：Q1 改为镜像 circle，两轴 total 同时 `<= 0` 才拒；补单测 |
| 4 | 零尺寸推理机制写错（窄 ROI 不走早退；arm64 两侧同样饱和） | 收：Q1 改成「早退或 NaN→CLIP 全零」两条路；删「本机 extent 可能不同」 |
| 5 | `_fill_mask` 区间 1472-1535 少函数右括号（硬错） | 收：Q4 改 1472-1537（实读复核 1536=`}`、1537 空行）；本报告偏差节记预检笔误 |
| 6 | 补 `endx/endy`、`FLT_MIN = MIN_POSITIVE`、旋转矩阵符号、`3*λ*λ` 左结合 | 收：Q2 四条已钉死 |
| 7 | 其余转写无问题 | 记 |
| 8 | 零生产改动漏 `main.rs` 穷举 match 与 `mask_opt` 分发 | 收：Q3 补两触点；实现清单与「改坏会红」表同列 |
| 9 | 测试会红（除第 3 条零尺寸缺口） | 收：第 3 条的 validate 单测补上 |
| 10 | `extract.sh` 的 405 total-guard 两处没点名 | 收：Q4 写明同批改 409 |
| 11 | (E1)/(E2) 取样与算术无问题 | 记（空白点距离 ~3250 px，报告「~3249」为舍入写法，改为 ~3250） |
| 12 | 裁剪三档窗口无问题 | 记 |
| 13 | A7R5 正对照形状参数没给全（会双零/必红） | 收：`radius [0.25,0.25]`、rotation 0、border 0.05，窗口 helper 对 9728×6656 算 |
| 14 | `border = 0` CLIP 例数值无问题 | 记 |
| 15 | extent 只核对照架侧；区域对照读基线 masked PNG | 收：Q4 两处措辞收紧（已改） |
| 16 | Q5 无问题 | 记 |

## 3 实现（按路径）

| 路径 | 改动 |
|---|---|
| `crates/lightamer-blend/src/mask.rs` | `EllipseShape`（六字段 + `proportional`，serde default）+ `Shape::Ellipse`（tag 2）；`for_each_float` 六 float；`hash64` 折 `proportional`；`validate` 负值 + 两轴 total 同时 `<= 0` 拒绝；`clip_c`（CLIP 比较形）；`rasterize_ellipse`（`_ellipse_get_mask_roi` + `_fill_mask` 逐行）与 `rasterize_shape` 分发；测试 3 法（validate/hash/旧圆 hash 常量）。 |
| `crates/lightamer-pipeline/tests/mask_oracle.rs` | 椭圆两法 + `ellipse_window` / `assert_ellipse_matches` / A7R5 常量；既有 5 法断言零改。 |
| `crates/lightamer-oracle/tools/extract.sh` | `mask` 条目 +4（16 → 20）；`--pins` total-guard 405 → 409。 |
| `crates/lightamer-oracle/upstream/MANIFEST.md` | `mask` 节 +4 行。 |
| `crates/lightamer-oracle/build.rs` | `UPSTREAM_SOURCES` +4。 |
| `crates/lightamer-oracle/csrc/mask_tu.c` | 四个 `.inc`；`_Static_assert(sizeof == 28)`、`offsetof(flags) == 24`；`run_ellipse` + `oracle_mask_ellipse_roi`。 |
| `crates/lightamer-oracle/src/lib.rs` | FFI 声明 + `probe_mask_ellipse_roi`（长度校验、返回 extent）；`MaskRegion` doc 改「mask probes」。 |
| `crates/lightamer-oracle/README.md` | B14-1b 节（纯追加）。 |
| `crates/lightamer-pipeline/src/cache.rs` | `mask_spec` 加 ellipse 成员；`mask_key_tracks_every_shape_field` 加 5 个椭圆字段变体（断言未改）。 |
| `crates/lightamer-history/src/settings.rs` | +1 测试：非有限 ellipse 落 `param: "mask"`（校验本体零改）。 |
| `crates/lightamer-engine/src/develop.rs` | +1 测试与 `ellipse_mask_json` 助手：存读回 + `proportional` 上链 + `mask: null` 清除。 |
| `apps/lightamer-cli/src/xmp.rs` | `mask_type::ELLIPSE`、`EllipseMask`（28 字节 LE）、`MaskShape::Ellipse`（type 32）；g13 黄金与 28 字节/type 32 断言。 |
| `apps/lightamer-cli/src/main.rs` | usage 行、`check_only`、`mask_opt` 的 wanted 表与分支、`parse_mask_ellipse`、两个解析测试（既有穷举 match 补 ellipse 臂）。 |
| `apps/lightamer-cli/tests/mask_gate.rs` | `EllipseMask` import、`ellipse_variant`、`ellipse_matches_baseline`（2 档 + 基线参照 + 区域正对照）、`mask_engine_ellipse_export_matches_probe`（引擎 == 探针）。 |
| `fixtures/oracle/expected-g13-exposure-ellipse.xmp` | 新黄金（由 g13 文档生成，逐字节）。 |
| `apps/lightamer-cli/README.md`、`fixtures/oracle/README.md`、`docs/ORACLE-BASELINE.md`、`docs/PIPELINE.md` | 探针选项/门、g13 与成员布局、§21、成形蒙版段 ellipse 一句。 |

## 4 对照架新增（纯追加）

- 四个逐字片段：`mask_ellipse_fill.inc`（`ellipse.c:1472-1537`，blob `b4b99a2e`）、
  `mask_ellipse_roi.inc`（`:1790-1998`，同 blob）、`mask_ellipse_flags.inc`
  （`masks.h:200-204`，`f9d1d368`）、`mask_ellipse_point.inc`（`masks.h:240-247`，同 blob）。
- `mask_tu.c`：两个布局断言（28 / offset 24）、`run_ellipse`（清零 + extent + rawprepare 桩栈）、
  `oracle_mask_ellipse_roi`；`src/lib.rs`：`probe_mask_ellipse_roi`。
- `extract.sh mask --check`：20/20 OK；`--pincheck`：OK（409 行）。
- 既有片段/入口零改：`mask_circle_roi.inc`、`mask_gradient_*.inc`、既有探针与既有 5 法全绿。

## 5 门的用例表（输入 / 期望 / 读数）

| 法（文件） | 用例 | 期望 | 读数 |
|---|---|---|---|
| `mask::tests::ellipse_validate_refuses_negative_or_empty_shapes` | 负 radius[0]/[1]/border；双轴空；成比例零半径；单轴退化；零半径 + 等距 border | 前四拒、后二过 | 6 passed 组内绿 |
| `mask::tests::ellipse_hash_tracks_every_rendered_field` | 六个 float + `proportional` 各翻一次 | 8 个 hash 互异 | 绿 |
| `mask::tests::old_circle_snapshot_hash_is_pinned` | B14-1a 单圆 spec | `0xa3bc09d7b0977e4a` | 绿 |
| `cache::tests::mask_key_tracks_every_shape_field` | 三形状 spec + circle/gradient/ellipse 字段变体 | 任一改动换键；无蒙版键不变 | 绿 |
| `settings::tests::non_finite_ellipse_refuses_under_the_mask_key` | `rotation = inf` | `OutOfRange{param:"mask"}` | 绿 |
| `develop::tests::set_stores_and_clears_an_ellipse_mask` | `develop.set` ellipse → 读回 → proportional 版 → `null` | 三态正确 | 绿 |
| `xmp::tests::g13_matches_golden_byte_for_byte` | exposure +1 + (E1) | 逐字节 | 绿 |
| `xmp::tests::ellipse_member_writes_the_28_byte_point_at_type_32` | encode_le | 28 字节、type 32、flags 末 4 字节 | 绿 |
| `main::tests::ellipse_mask_keeps_the_command_line_order_and_flags` | 椭圆/圆/椭圆交错 + PROP 0/1 + 非法 | 顺序与标志保持；非法 usage | 绿 |
| `mask_oracle::ellipse_matches_oracle_bitwise` | grid 4/3/2/1、rotation 0/30/−75、radius 两向、proportional、offset、部分/全在外、border=0 rim | 全部 `to_bits` 相等；非 7 例有羽化/extent | **2 法绿**（`ellipse_*` 过滤）；判别实验见 §7 |
| `mask_oracle::cropped_ellipse_matches_oracle_bitwise` | DNG 5920×3950 + crop 140/96 三档；A7R5 9728→9568 正对照 | 逐位相等 + 正对照不同 | 绿 |
| `mask_gate::ellipse_matches_baseline`（22 MP） | (E1)/(E2) + empty/noblend 参照 | 四硬门 + 区域正对照 | 见 §8 |
| `mask_gate::mask_engine_ellipse_export_matches_probe`（22 MP） | develop.set (E1) vs 探针 | PNG 逐字节 | 见 §8 |

## 6 产品代码改动 → 改坏会红的测试

| 改动 | 改坏会红的测试 |
|---|---|
| `EllipseShape` serde 字段 / `Shape::Ellipse` | `develop::set_stores_and_clears_an_ellipse_mask`（JSON 往返）、`xmp::g13`（写口字节） |
| `tag` / `for_each_float` / `hash64` 折 `proportional` | `ellipse_hash_tracks_every_rendered_field`、`cache::mask_key_tracks_every_shape_field`、`old_circle_snapshot_hash_is_pinned` |
| `validate` 三元规则 | `ellipse_validate_refuses_negative_or_empty_shapes`；settings 负值门（`validate_rejects_unrenderable_mask` 仍走 circle） |
| `clip_c` / `_fill_mask` / 轮廓 / bbox / 双线性 | `mask_oracle::ellipse_*`（逐位；实测 NaN 穿透版即红，§7）与 22 MP 门 |
| `rasterize_shape` 分发 | 同上（缺臂 = 平面前提失败/编译失败） |
| 对照架片段 / 桩 / 探针 | `mask_oracle::ellipse_*` + `extract.sh mask --check` + `_Static_assert`（编译期） |
| `xmp::EllipseMask::encode_le` / type bits | `ellipse_member_writes_the_28_byte_point_at_type_32`、`g13`、22 MP 门（夹具被基线读取） |
| `main::mask_opt` wanted 表 / 分支 / `parse_mask_ellipse` | `ellipse_mask_keeps_the_command_line_order_and_flags`（只进表不进分支会按 gradient 解析报 usage；穷举 match 缺臂编译失败） |
| 缓存键（经 `hash64`） | `cache::mask_key_tracks_every_shape_field` |
| history 非有限扫描（经 `for_each_float`） | `non_finite_ellipse_refuses_under_the_mask_key` |

## 7 全套校验命令与结果（2026-12-09，最终树 = 本报告同批提交）

| # | 命令 | 结果 |
|---|---|---|
| 1 | `Scripts/machine-guard.sh` | `GUARD PASS (heavy=0 free=48% …)`；22 MP 起跑前当场量 47–49%（见 §8） |
| 2 | `CI=1 cargo build --workspace --all-targets --locked` | exit 0；全日志 `grep warning` 零命中（含 oracle 新 TU） |
| 3 | `CI=1 cargo fmt --all --check` | 0 diff |
| 4 | `CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets --locked -j6 -- -D warnings -D clippy::perf -D clippy::indexing_slicing -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic -D clippy::todo -D clippy::unimplemented` | exit 0 |
| 5 | `CI=1 Scripts/rust-test.sh`（最终树） | **1510 passed / 0 failed / 59 ignored**（基线 1500 + 10 非忽略；忽略 57 + 2） |
| 6 | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` | exit 0，31 crate |
| 7 | `cargo xtask layers` / `check-order-sync --upstream …` / `check-no-iop-names` / `check-ashift-manual` / `check-oracle-symbols` | 31 crates / 97 模块 / 97 names 4 roots clean / 13 fields / **464** 符号（+1 蒙版探针）无重复 |
| 8 | `cargo deny check` | `advisories ok, bans ok, licenses ok, sources ok` |
| 9 | `Cargo.lock` | `git diff ad51cc4f..HEAD -- Cargo.lock` 为空 |
| 10 | `extract.sh mask --check` / `blend` / `blend-params` / `--pincheck` | 20/20、3/3、5/5 OK；`PINCHECK OK`（409 行） |
| 11 | `CI=1 Scripts/rust-budget.sh` | overall **PASS**（target 18249MB ≤ 20GB；iop-color 9s ≤40s；两条 UNRELIABLE = swap 7812MB/load 2.20 环境噪声） |
| 12 | `node ohmyrust.mjs audit --cwd <crate>`（blend/pipeline/history/engine/oracle/cli） | history **PASS**（100/0/0）；blend 90/0/2（两条 `RAW_BOOL_PARAM` 在既有 `fold_shape`/`fold_into` 行 500/512，非本批）；pipeline/engine/oracle/cli 报既有约定差（多行 `SAFETY`、bool 参数等），**无一条落在本批新行**（逐文件核过：engine 仅 `develop.rs:1`、cli 仅 `main.rs:557-779`；pipeline 的 `mask_oracle.rs`/`cache.rs` 无 finding）——按 AGENTS 只记录不处置 |

**测试数增量（逐文件）**：`lightamer-blend` +3（`ellipse_validate_*`、`ellipse_hash_tracks_*`、
`old_circle_snapshot_hash_is_pinned`）、`mask_oracle` +2、`lightamer-history` +1、
`lightamer-engine` +1、`xmp` +2（g13、28 字节断言）、CLI bin +1、`mask_gate` +2（`#[ignore]`）
= 非忽略 +10 / 忽略 +2；**1500 + 10 = 1510、57 + 2 = 59**。修复自审 E2 后 xmp 由 30 回到 31
（g12 恢复），全套由 1509 回到 1510。

**CLIP 判别实验**（自审反向对照，已还原）：把 `rasterize_ellipse` 的 `clip_c(ratio)` 临时换成
NaN 穿透的 `clamp_c(ratio, 0.0, 1.0)` → `ellipse_matches_oracle_bitwise` 红：
`border-zero: pixel 1808 differs (ours 0x7fc00000 = NaN, oracle 0x3f800000 = 1)`——rim 的 `0/0`
NaN 经 `0 * NaN` 扩散到共点像素，证明该门对 `CLIP`/`CLAMP` 确有鉴别力。还原后同法绿，
`git status --porcelain --untracked-files=no` 空。

## 8 22 MP 门的状态（未跑）

**未跑**（红线 9）。起跑前当场量（13:29–13:31，全套测试与静态门之后、空闲等待）：
`System-wide memory free percentage` = **47 / 49 / 48**，连续三读低于 55% 线；`machine-guard`
同时报 free 48%。按红线 9 不循环重试，四道既有门与两道新门（`ellipse_matches_baseline`、
`mask_engine_ellipse_export_matches_probe`）的命令、夹具与断言全部就位，由塔台在达线环境补跑：

```text
Scripts/machine-guard.sh
CI=1 cargo test --release -p lightamer-cli --test mask_gate --locked -- \
  --ignored --exact <测试名> --nocapture          # 一道一道跑，每道前后 defaults export 比对
```

因此本 lane 的跨实现证明 = 逐位对照架（C 逐字片段 ⊇ `_ellipse_get_mask_roi` + `_fill_mask`，
全部采样 `to_bits` 相等，含未裁剪 5920×3950 + crop 140/96 三档与 A7R5 9728→9568 正对照）+
合成裁剪例；22 MP 整链读数留待塔台。

## 9 偏差

1. **预检的 `_fill_mask` 区间**：`B141B-preflight.md` §0A/§1 写 `1472-1535`，实读 1535 是
   `for` 的右括号、**1536 才是函数右括号**（1537 空行）。照既有片段惯例取 **1472-1537**；
   按 1535 抽取会缺 `}`、编译不过（设计评审第 5 条同判，已在 §2 处置）。
2. **零尺寸 ellipse 取拒绝**：`validate` 镜像 circle 的退化规则（两轴 total 同时 `<= 0`），
   上游此时渲空（`l = 0`、包围盒经 UB 转换）。这是「拒绝不可渲染形状」的既有口径，不是
   渲染行为偏离；单轴退化与零半径 + 等距 border 仍放行（有单测）。
3. **`M_PI` 未加 shim 定义**：`<math.h>` 在本机 `cc -std=c11` 下已提供（值 = `std::f64::consts::PI`），
   逐字片段直接编译通过；不新增宏。
4. **测试 helper 的 clippy 适配**：`ellipse_window` 用 `f32::midpoint`；`mask_oracle` 文件级
   allow 新增 `cast_precision_loss`（仅该 helper 的 u32/i32→f32 窗口算术）。
5. **自审 E2（本 lane 自己的事故）**：插入 g13 时把 `g12_matches_golden_byte_for_byte` 的
   函数行替换掉，导致 g12 黄金断言消失而全套仍绿（1499+10=1509）。自审反向对照恢复该测试
   得 1 passed（编码器未漂移），已原样补回；全套回到 1510。教训：**「只许追加」的编辑要按
   `git diff` 的删除行核**（本批最终 `git diff ad51cc4f..HEAD -- '*.rs' | grep '^-.*fn '` 只剩
   零条）。
6. **引擎路 22 MP 门的 ignore 理由**按实际改（只跑 Engine + probe，不启动基线二进制）。

## 10 挂账

- 22 MP 四道既有门 + 两道新门待塔台补跑（§8 命令）。
- 双轴 total 极小的 ellipse（`l` 截断为 0 但总长 > 0）沿上游退化路径：两边平面都是零，
  extent 在 x86 的 C 转换下可能不同（本机 arm64 与 Rust 都饱和）；`validate` 不拦这种形态，
  未做门。
- 其余形状（path）、组算子与每形状不透明度/反转照计划留给 B14-1b′ / B14-1c；非装载器
  坐标变换留给 B14-3a。

## 11 风险

- `cosf/sinf/sqrtf` 走本机 libm（与对照架同一库）；换 libm 或跨机时逐位门先红（既有先例）。
- 22 MP 未跑：跨实现证明目前只有逐位对照架 + 合成裁裁剪例，整链行为待塔台读数确认。
- `ellipse_window` 的几何 helper 用连续值选窗；每例的「窗内有羽化」断言是运行时兜底，
  不是编译期保证（若未来改形状参数导致窗空，门会红而不是假绿）。

## 12 自审处置（`B141B-review.log` 首行 `FAIL / 2 error + 3 minor`，编号 1:1）

| # | 意见 | 处置（附证据） |
|---|---|---|
| E1 | 报告不完备：结论头占位、§7/§8 缺失、§5 悬空引用 | **收**：本报告 §3–§13 已补齐；结论头落为「实现完成 + 1510/0/59 + 22 MP 未跑（读数 47–49%）」；§5 的「见 §7」改「见 §8」（`grep -n "见 §8"` 两处）。 |
| E2 | 既有黄金 g12 断言被 g13 替换删除 | **收**：`apps/lightamer-cli/src/xmp.rs:1291-1298` 现为 `g12_matches_golden_byte_for_byte`（`grep -n "fn g12_matches"` 命中；`cargo test -p lightamer-cli --lib xmp::tests` = **31 passed**；全套 1510）。 |
| m1 | `mask.rs` 模块文档仍写 circle/gradient | **收**：`crates/lightamer-blend/src/mask.rs:2-11` 现列 circle/ellipse/gradient 与 `ellipse.c:1790`/`:1472`。 |
| m2 | `DT_MASKS_ELLIPSE` 行号写 45，实为 44 | **收**：`apps/lightamer-cli/src/xmp.rs:852` 现为 `masks.h:44`。 |
| m3 | 引擎路门 ignore 理由写了不需要的基线二进制 | **收**：`apps/lightamer-cli/tests/mask_gate.rs:1009` 现为 `"22 MP engine + probe renders (memory line; no baseline binary)"`。 |

自审的反向对照 2（`clamp_c` → `border-zero: pixel 1808` NaN vs 1）已记入 §7；收尾
`git status --porcelain --untracked-files=no` 为空（自审自己核过，修复后本 lane 复核亦空）。

## 13 验收清单

- [x] 设计 Q1–Q5 落盘 + 独立设计评审 `GO / 16 issue` 逐条处置（§1–§2）
- [x] 对照架四类片段（mask 20 / manifest 409 / total-guard 409）+ TU 静态断言与 `run_ellipse` + `probe_mask_ellipse_roi`
- [x] 模型（tag 2、六 float、`proportional` 折 hash、validate 三元规则、旧圆 hash 常量钉住）
- [x] 逐行转写（ROI 路 + `_fill_mask` + `CLIP`）与分发
- [x] 逐位门：有效区矩阵 + 未裁剪/crop 三档 + A7R5 正对照 + `border=0` rim（2 法绿；CLIP 判别实测）
- [x] 快测：validate/hash/cache/history/engine/XMP g13/解析顺序（逐条见 §5）
- [x] 探针 `--mask-ellipse` + 28 字节 XMP 成员 + g13 黄金
- [x] 22 MP 门代码与断言就位（`ellipse_matches_baseline` / `mask_engine_ellipse_export_matches_probe`）
- [ ] 22 MP 实跑：**未跑（内存 47–49%）**，读数与命令见 §8
- [x] 全套 1510 / 0 / 59、静态门全绿、`Cargo.lock` 零改（§7）
- [x] 独立自审 `FAIL / 2 error + 3 minor` 全处置（§12）
- [x] 文档（ORACLE-BASELINE §21、PIPELINE、两个 README）与报告同批
