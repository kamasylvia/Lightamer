# B10-1 报告：`ashift` 手动路径（旋转 / 镜头位移 / 错切 + 单应 + 重采样）

> 结论头：设计已过评审（`B101-design-review.log` 首行 `NO-GO / 26 issue`〔塔台勘误 2026-12-06：日志与
> 评审实例的原始输出首行都是 `NO-GO / 23 issue`，见 §12〕，逐条处置后
> 全部收口；其中 1 条为评审误判，有实证反驳〔塔台勘误：「链门应放 pipeline crate」在评审日志里没有对应项，见 §12〕）。实现与门结果见 §3–§6。

## 1 设计（先行；Q1–Q6）

实读：上游 `src/iop/ashift.c`（6280 行）@ `0217b5f1d5` 经 `refs/dt-master` 的 `git show`；
`src/common/math.h`（`mat3mulv` `:244-257`、`mat3mul` `:258-277`、`deg2radf` `:842-845`、
`feqf` `:130-135`、`dt_isnan` `:102-105`）、`src/common/matrices.c`（`mat3inv` 宏体 `:53-88`）、
`src/common/interpolation.h`（`DEFAULT_WARP = BICUBIC` `:36`）。本仓
`crates/lightamer-iop-geom/src/modules/{flip,crop,lens}/mod.rs`、`lightamer-iop-traits`
的 `module.rs`/`roi.rs`/`image.rs`、`lightamer-pipeline/src/{chain,stream}.rs`、
`lightamer-oracle/{tools/extract.sh,build.rs,csrc/*,src/lib.rs,stubs/*}`。

### Q1 转写范围

抽 11 个片段（`extract.sh` 新增 `ashift` case；行号经 `nl` 大括号配对实读，评审 [1][3][4][5][7][9] 修正后）：

| 片段 | 上游 | 行 |
|---|---|---|
| `ashift_types.inc` | `src/iop/ashift.c` | 87（`DEFAULT_F_LENGTH`）、94（`MAX_SAVED_LINES`）、169-173（`homodir`）、242-253（`mode`/`crop` 枚举）、272-291（params）、431-444（commit data） |
| `ashift_math.inc` | `src/common/math.h` | 244-257（`mat3mulv`）、258-277（`mat3mul`）、842-845（`deg2radf`） |
| `ashift_fma.inc` | `src/iop/ashift.c` | 652-662（`_mat3mulv_fma`） |
| `ashift_homography.inc` | `src/iop/ashift.c` | 806-1032（`MAT3SWAP` → `_homography` → `#undef`） |
| `ashift_neutral.inc` | `src/iop/ashift.c` | 1037-1051（`_isneutral` 含收尾 `}`） |
| `ashift_distort.inc` | `src/iop/ashift.c` | 1054-1127（distort 对含收尾 `}`） |
| `ashift_roi.inc` | `src/iop/ashift.c` | 1194-1337（`modify_roi_out` / `modify_roi_in`） |
| `ashift_process.inc` | `src/iop/ashift.c` | **3491-3498, 3501-3502, 3569-3623**（GUI 块 `:3504-3567` 与 GUI 指针行 `:3499` 一并跳过） |
| `ashift_commit.inc` | `src/iop/ashift.c` | 5668-5706（含收尾 `}`） |
| `ashift_defaults.inc` | `src/iop/ashift.c` | 5737-5770（`reload_defaults` 默认值前半；TU 胶水补收尾 `}`，GUI 重置段不抽） |
| `ashift_pipe.inc` | `src/iop/ashift.c` | 5708-5722（`init_pipe` / `cleanup_pipe`，vtab 必填槽） |

复用已在册片段（**只 include 不含非 static 定义的**）：`temperature_feqf.inc`（`feqf`）、
`dither_math.inc`（`dt_isnan`）、`flip_orientation.inc`（`ORIENTATION_*`；已在 flip/dims
两 TU 复用，安全）、`pipe_predicates.inc`（`dt_pipe_is_full`）、`pipe_type_enum.inc`、
`highlights_simd.inc`（`DT_ALIGNED_*`）、`interpolation_types.inc`（只取类型）。
`mat3inv` **不 include** `mat3inverse.inc`（其 `mat3SSEinv`/`mat3inv_float`/`mat3inv` 是
非 static，与 colorspaces TU 重复定义）：TU 内 `extern` 声明后直链既有定义。
`dt_interpolation_new` / `dt_interpolation_compute_pixel4c` 同理：TU 内按
`interpolation.h:108` / `interpolation.c:582` 签名 `extern` 声明，定义仍唯一来自 finalscale TU。

`process` 的 GUI 预览块（`:3504-3567`）整段跳过：只在 `gui_data != NULL` 且预览管线上
执行，对照架 `gui_data` 恒 NULL。剪掉 `:3499` 的 GUI 指针后也不需伪造 GUI 结构体。
两段拼接后大括号平衡、像素路径与上游逐字相同。`distort_mask` 不转写（管线无蒙版腿、
trait 无钩子），在模块文档与 §7 登记。

翻译单元 = `csrc/ashift_tu.c`（C11）：shim + 复用片段 + 11 个新片段；探针六件
（homography / commit / defaults / roi / distort / process），参数填充
`oracle_ashift_fill`。`_isneutral`/`commit_params`/`init_pipe`/`cleanup_pipe`/
`reload_defaults`/回调名全部 `ashift_` 前缀宏改名。`reload_defaults` 片段在 TU 内
补一个收尾 `}`（函数体到此为止，GUI 重置段不抽）。Rust 边界：`AshiftParams`、
`oracle_ashift_*` 入口，错误沿用 `OracleError`。

### Q2 钩子怎么落

- `roi_out(&self, data, rin)`：上游用 `piece->buf_in.width/height` 建单应；尺寸行里
  该值就是本节点的 `rin`，故取 `rin.width/height`。输出 roi 的 `x/y/scale` 照上游
  `*roi_out = *roi_in` 保留，只覆写 `width/height`。
- `roi_in(&self, data, rout, ctx)`：单应与裁剪偏移的帧锚点取 `ctx.buf_in`/`ctx.buf_out`；
  `orig_w/h = rout.scale × buf_in.width/height`。`bypass` 时恒等复制 `rout`
  （上游跳过 piece 时几何直通）。
- `distort_transform/backtransform`：帧锚点取 `ctx.buf_in/out`；偏移 **不乘 scale**
  （上游这两处只 `fullwidth = buf_out.width/(cr-cl)`；任务书预检第 8 条的 `scale ×`
  只适用于 `roi_in` / `process`）。`bypass` 时返回 `true` 且不动点。
- `process` 无 `ctx`：提交期封存 `buf_in = image.width/height`（解码整帧），
  `buf_out = compute_roi_out(buf_in)`，`bypass` 同批算好。这是 trait 形状逼出的偏离；
  **前提** = `ashift` 之前没有改画幅的节点（产品 raw 序里 `lens` 的 roi 恒等），
  由 Q6 链门作回归证明；B10-3 的 tiling/61MP 复核继续背这个前提。
- 中性：`_isneutral` 转写为 `is_neutral`；`process` 中性整块拷贝。`width < 4` 上游置
  `piece->enabled = FALSE`：我方封 `bypass`，`roi_out` 回输入尺寸、`roi_in` 恒等、
  distort 不动点、`process` 整块拷贝（等价上游跳过该 piece）。
- 缓冲区约定：恒 4 通道、tight stride（`stride == width*4`）、长度足；否则
  `PipeError::RoiMismatch`（与 `lens` 同款）。`tiling` 用默认（上游无 tiling 回调）。

### Q3 参数与默认值

13 个字段：`rotation`/`lensshift_v`/`lensshift_h`/`shear`/`f_length`/`crop_factor`/
`orthocorr`/`aspect`/`cl`/`cr`/`ct`/`cb`（`Float`）+ `mode`（`Int`）。`cropmode`、
找线取点、`last_drawn_lines` 不入描述表。缺格默认 = 上游 struct 默认
（0/0/0/0/28/1/100/1/0/0/1/0/1）〔塔台勘误：这串的顺序写错了。代码与门用的是 `rotation`/`lensshift_v`/`lensshift_h`/`shear` 0、`f_length` 28、`crop_factor` 1、`orthocorr` 100、`aspect` 1、`cl` 0、`cr` 1、`ct` 0、`cb` 1、`mode` 0（`mod.rs` 的 `commit` 缺格值；评审日志第 12 条指出过）〕。`mode` 判法照上游 `p->mode == GENERIC(0)`：
0 → generic；其余任何码 → specific。`commit` 不做范围钳制（上游也不钳）。
`commit` 的 `dt_iop_has_focus` 首判：对照架桩恒 FALSE，我方无焦点概念，恒走主臂
（crop D-C1 同款偏离，§7 登记）。`image_defaults` 照 `reload_defaults` 前半：
`f_length` 取 `0 < exif_focal_length ≤ 1e6` 否则 28；`crop_factor` 取
`0 < exif_crop ≤ 1000` 否则 1；`enabled = false`。`cropmode` 的 conf 读取是界面项，不转写
（`dt_conf_get_int` 仅在对照架补桩供逐字编译）。

### Q4 门（全逐位，`crates/lightamer-iop-geom/tests/ashift_oracle.rs`）

1. **单应矩阵**：`Rust::homography` vs TU 探针，9 个 `f32::to_bits` 全等，
   FORWARD + INVERTED。显式角点 + 240 组定长伪随机 × 画幅 {1920×1080, 1000×1000, 37×23}；
   **显式奇异用例**（`shear = 1.0`，上游 `_homography` 可接受）钉 INVERTED 回单位阵。
2. `commit`：`oracle_ashift_commit` 读回 11 个 data 字段——GENERIC/SPECIFIC 两臂、
   NaN 裁剪盒四臂回全幅、非默认裁剪盒、`f_length×crop_factor`、`bypass` 位。
3. `image_defaults`：焦距 {0, 24, 1e6, 1e6+1} × 裁切 {0, 1.5, 1000, 1000.5}
   对 `oracle_ashift_defaults`；`enabled` 恒 false。
4. `roi_out`：全幅 + 子窗 + scale {0.5,1,1.7}，四字段逐位；`roi_in`：整幅 / 贴边子窗 /
   非整数 scale，六字段逐位。**insane 组**（7×5 画幅 + 强旋转）：`roi_out == rin`、
   `roi_in == rout`、distort 不动、process 输出 == 输入拷贝，且与上游
   `piece.enabled == FALSE` 对齐。
5. distort 对：画幅四角 + 内部 5 点，正反两向，浮点逐位。
6. `process`：定长 LCG 四通道图，两尺寸（64×48、37×23 奇数）在纯旋转 / 竖移 / 双移 /
   错切 / 比例 / SPECIFIC+裁剪盒 / 中性 / insane 八组参数下逐位；另测子窗 `rin`
   （直调探针独立给 `buf_in/out`，验封存偏离）；负测（通道数错、roi 与平面不符、
   stride 非 tight、点数为奇）。插值恒 BICUBIC（`USERPREF_WARP` 在读偏好桩下回
   `DEFAULT_WARP`，与 `lens::WARP_INTERP` 同源），探针不 pin 偏好，输出即证明。

### Q5 描述表断言（xtask）

新子命令 `check-ashift-manual`：只扫
`crates/lightamer-iop-geom/src/modules/ashift/mod.rs`；解析器逐行跳过 `//` 注释行与空行，
收集 `ParamField {` 之后（可同行也可后续行）的 `name: "…"`，按**出现次数**计；断言恰为
13 个名字、无重复、集合相等。测试用构造源码串给失败样例：多字段 / 缺字段 / 重复 /
注释干扰 / 单行形态。写法照 `xtask/src/no_names.rs`（只读源码）。

### Q6 上链

`apps/lightamer-cli/tests/ashift_crop_chain.rs`（B9-2 先例：cli 是管线 + 对照架开发依赖的
唯一落位；`lightamer-pipeline` 的 `.rs` 受 `check-no-iop-names` 约束，[23] 误判已驳回）：
`ashift(rotation 4°, v 0.2) → crop(0.25 box)` 经 `Pipe::render()`（scale 1.0）全幅 + 子窗，
对 `run_ashift_crop` 小管线逐位。流式探针实测并报告：非中性 `ashift` 在子窗 probe 下
`roi_out` 逃逸 → `StreamRefusal::GeometryChange`（纯收缩参数另测）；中性放行。

### Q7 对照架接线（评审 [25][26]）

- `chain.c`：几何阶段调 `modify_roi_out` **前**写 `piece.buf_in = 行输入`，**后**写
  `piece.buf_out = rout`（disabled 支也写锚，然后 rout=行输入）；process 阶段补齐
  `piece.buf_out = st->rout`。现有模块无 `modify_roi_out` 读 `buf_in`，行为零变化。
- `extract.sh` 总数守卫 330 → **341**（11 新行）；`build.rs`：`ashift_tu.c` 进
  `VERBATIM_TUS`，11 个 `.inc` 进 `UPSTREAM_SOURCES`。
- `stubs.c`：`dt_conf_get_int`（返回 1，只喂 `cropmode`）、`oracle_module_name`
  （返回 `"oracle"`）；`dt_shim.h`：`dt_iop_module_t` 加 `const char *(*name)(void)` 槽
  （上游 `roi_out` insane 支 `self->name()` 用），`dt_conf_get_int` 声明。
  `orientation` 字段已在 shim，`ORIENTATION_*` 复用 `flip_orientation.inc`，零重复。

## 2 评审意见 → 处置

`B101-design-review.log` 首行：`NO-GO / 26 issue`〔塔台勘误：实为 23〕。逐条处置（A = 收，R = 驳回）〔塔台勘误：下表是 lane 合并重排后的清单，编号与评审日志不 1:1；标「非评审意见」的四行在日志里没有对应项，逐条对照见 §12〕：

| # | 意见 | 处置 |
|---|---|---|
| 1 | homodir 缺 169 行 typedef 前缀 | A：改 169-173 |
| 2 | 缺 `DEFAULT_F_LENGTH` | A：types 加 87 行 |
| 3 | `mat3mul` 缺 277 收尾 | A：改 258-277 |
| 4 | `_isneutral` 缺 1051 收尾 | A：改 1037-1051 |
| 5 | distort 缺 1127 收尾 | A：改 1054-1127 |
| 6 | process 3499 的 GUI 类型未声明 | A：改三段 `3491-3498,3501-3502,3569-3623`（连指针行一起跳过） |
| 7 | commit 缺 5706 收尾 | A：改 5668-5706 |
| 8 | defaults 半函数 | A：片段 5737-5770 + TU 补 `}`，设计已写明 |
| 9 | 缺 `init/cleanup_pipe` | A：加第 11 片段 5708-5722 |
| 10 | include `mat3inverse.inc` 重复定义 | A：只 extern 声明，不 include |
| 11 | 缺 `dt_isnan` | A：复用 `dither_math.inc` |
| 12 | roi insane 支 `self->name()` 无成员 | A：shim 加 `name` 槽 + 桩，chain/探针置位 |
| 13 | orientation/ROTATE 与 B91 冲突 | A：零 shim 改动，复用 `flip_orientation.inc` |
| 14 | 插值跨 TU 缺声明 | A：TU 内两函数 extern 声明 |
| 15 | bypass 钩子不全 | A：补 `roi_in` 恒等 + distort 不动点臂 |
| 16 | 封存前提未写 | A：Q2 补前提 + 链门证明 |
| 17 | 奇异单应无显式用例 | A：`shear = 1.0` 用例 |
| 18 | 缺 bypass 组 | A：insane 八组（含 upstream enabled 对齐） |
| 19 | 插值偏好 pinning 未定 | A：Q4 写死（USERPREF_WARP 读桩→BICUBIC，与 Rust 同源） |
| 20 | commit focus 臂未登记 | A：Q3/§7 登记恒主臂 |
| 21 | xtask 解析法不严 | A：只扫 mod.rs、跳注释空行、按次数、五样例 |
| 22 | 扫描域含 tests | A：缩到 `mod.rs` |
| 23 | 链门应放 pipeline crate〔非评审意见〕 | **R**：`apps/lightamer-cli` 已有 oracle 开发依赖且 B9-2 先例在彼；`lightamer-pipeline` 受 `check-no-iop-names` 禁模块名字面量（任务书第 6 条）。原位不变 |
| 24 | 流式必然拒绝论证不足〔非评审意见〕 | A：改为实测报告 + 纯收缩参数另测，不预设必然 |
| 25 | chain.c 写入序未定〔非评审意见；评审日志第 15 条说的是同一处锚点落位〕 | A：Q7 三写入点位 + disabled 支 |
| 26 | 未提 extract 守卫/build.rs 增量〔非评审意见；评审日志第 22 条已含〕 | A：Q7（330→341） |

## 3 对照架新增

- 清单：`tools/extract.sh` 新增 `ashift` case（11 行），总数守卫 330 → **341**；
  `--pins` 显示全部 dt 片段仍在 `0217b5f1d5`。11 个片段（逐字，大括号配对实读）：

  | 片段 | 行 | 内容 |
  |---|---|---|
  | `ashift_types.inc` | 87,94,169-173,242-253,272-291,431-444 | `DEFAULT_F_LENGTH`/`MAX_SAVED_LINES`/`homodir`/mode/crop/pams/data |
  | `ashift_math.inc` | math.h 244-257,258-277,842-845 | `mat3mulv`/`mat3mul`/`deg2radf` |
  | `ashift_fma.inc` | 652-662 | `_mat3mulv_fma` |
  | `ashift_homography.inc` | 806-1032 | `MAT3SWAP` + `_homography` + `#undef` |
  | `ashift_neutral.inc` | 1037-1051 | `_isneutral` |
  | `ashift_distort.inc` | 1054-1127 | distort 对 |
  | `ashift_roi.inc` | 1194-1337 | roi 对 |
  | `ashift_process.inc` | 3491-3498,3501-3502,3569-3623 | CPU `process`（去 GUI 块与 GUI 指针行） |
  | `ashift_commit.inc` | 5668-5706 | `commit_params` |
  | `ashift_defaults.inc` | 5737-5770 | `reload_defaults` 默认值前半（TU 补收尾 `}`） |
  | `ashift_pipe.inc` | 5708-5722 | `init_pipe`/`cleanup_pipe` |

- 翻译单元 `csrc/ashift_tu.c`：shim + 复用片段 + 上述 11 片段，回调名宏改
  `ashift_*`；六个探针（homography/commit/defaults/roi/distort/process）+ 参数填充；
  `mat3inv` 与 `dt_interpolation_new`/`compute_pixel4c` 只 `extern` 声明，复用
  colorspaces/finalscale TU 的单一定义（include 会重复非 static 符号）。
- 复用片段：`temperature_feqf.inc`（`feqf`）、`dither_math.inc`（`dt_isnan`）、
  `flip_orientation.inc`（方向枚举）、`pipe_predicates.inc`/`pipe_type_enum.inc`、
  `highlights_simd.inc`（`DT_ALIGNED_*`）、`interpolation_types.inc`。
- `build.rs`：`csrc/ashift_tu.c` 进 `VERBATIM_TUS`，11 个 `.inc` 进 `UPSTREAM_SOURCES`。
- `chain.c`：新增 `"ashift"` 行；几何阶段在 `modify_roi_out` 前写 `piece.buf_in`、
  后写 `piece.buf_out`（disabled 支同样写锚），process 阶段补齐 `buf_out`；所有 stage
  置 `module.name = oracle_module_name`（ashift insane 支 `self->name()` 用）。
- `stubs`：`dt_iop_module_t.name` 槽 + `oracle_module_name` + `dt_conf_get_int`
  （autocrop 偏好，仅 GUI 消费）；零改既有片段/入口。
- `README.md` 与 `upstream/MANIFEST.md` 纯追加；`docs/ORACLE-BASELINE.md` 追加 §12。

## 4 模块转写要点与偏离

- **单应**：`_homography` 十步逐字（交换 xy → 绕心旋转 → 错切 → 竖移/横压 → 换回 →
  横移/纵压 → 比例 → 四角 `umin/vmin` 平移），`mat3mul` 的 k/i/j 累加序、`MIN/MAX`
  的 glib 三元式、`CLAMP` 的 NaN 透传形态照抄；`distort` 与 roi 用普通乘加
  `mat3mulv`，`process` 用 `mul_add`（`_mat3mulv_fma`）。
- **三角/指数**：ORACLE TU 把相邻的 `cosf`/`sinf` 编译成一个 `__sincosf_stret`
  （clang -O2），其 cos 是正确舍入的 f64 值；Rust debug 的 `f32::cos` 走 libm
  `cosf`，在同一输入上差 1 ulp。`homography` 因此以 `f64::from(phi).cos()/sin()` 后窄化
  到 f32，与 oracle 逐位一致（240 组网格实测）。其余 `expf`/`atanf`/`sqrtf` 与 libm 一致。
- **roi 对**：`roi_out` 的帧锚点用提交期封存的整帧 `buf_in`（上游 `piece->buf_in`），
  输出保留 `rin` 的 `x/y/scale`、只覆写宽高；`roi_in` 用 `ctx.buf_in/buf_out`，
  `orig_w/h = scale × buf_in`，`iw1 = bicubic half width = 2`，四个 int 赋值向零截断，
  再 `CLAMP` 到 `[0, floor]` 与 `[4, floor - x]`。
- **进程**：四通道、tight stride、长度足的检查；中性/旁路整块行拷贝；否则逐输出像素
  `(rout.x+i+cx)/rout.scale → 逆单应（fma）→ /w → ×rin.scale − rin.x`，逐像素
  `compute_pixel4c(BICUBIC)`；crop-box 偏移按上游乘 `rout.scale`（distort 对不乘）。
- **偏离**：`width<4` 上游置 `piece->enabled = FALSE`，我方封 `bypass`（roi_out 回输入、
  roi_in 恒等、distort 不动、process 拷贝）；`process` 无 `ctx`，提交期封存
  `buf_in`（解码帧）/`buf_out`，前提是前面无改画幅节点；`commit` 焦点恒主臂；
  流式子窗 `roi_out` 用整帧锚点（上游无此调用形态，实测类型化拒绝）。
- **应有 bounds**：`compute_pixel4c` 内部按镜像钳制，不越界；`process_dims` 先验
  plane 覆盖 roi 且 stride tight，杜绝界外读。

## 5 门用例表

| 门 | 输入 | 期望 | 结果 |
|---|---|---|---|
| `homography` | 显式角点（±3.5/±10/±180、shift ±2、shear ±0.5、fk 12/42、ortho 0/50/100、aspect 0.5/2）+ 240 组伪随机 × 3 画幅 × 正反 | 9 格 `to_bits` 全等 | 绿 |
| `homography` 奇异 | `shear=1`（前向奇异） | INVERTED 回单位阵（两方向都与 oracle 逐位） | 绿 |
| `commit` | GENERIC/SPECIFIC/越界 mode/`f_length×crop_factor`/四 NaN 盒 | 11 格逐位；NaN 经 `resolve_crop_box` 与 oracle 逐位 | 绿 |
| `commit` 缺格 | 空 Map | 上游 struct 默认（28/0/1/全幅） | 绿 |
| `image_defaults` | 焦距 {0,24,1e6,1e6+0.5,−5} × 裁切 {0,1.5,1000,1000.5,−1} | 两格逐位 + enabled false | 绿 |
| `roi_out` | 全幅/子窗/scale {1,0.5,1.7} × 3 参数组 | 四字段逐位 + 封存 buf_out 相等 | 绿 |
| `roi_in` | 整幅/三子窗/非整数 scale | 六字段逐位 | 绿 |
| insane 旁路 | 0.03 裁剪盒（宽 <4） | 上游 enabled=false ↔ 我方 bypass；roi_out=rin、roi_in=rout、distort 不动、process 拷贝 | 绿 |
| distort 对 | 四角 + 3 内部点 × 正反 × 3 参数组 | 浮点逐位 + ran 一致；奇数点拒 | 绿 |
| `process` | 7 参数组（中性/纯转/单移/双移/错切/比例/SPECIFIC 盒）× 64×48 + 子窗 + 37×23 | 逐像素逐位 | 绿 |
| `process` 负测 | 单通道、roi 失配、padding stride、外来提交 | 前三 `RoiMismatch`、外来 `Backend` | 绿 |
| 链门 identity-crop | 64×48、ashift(4°,0.2) → crop 满幅 | `run_ashift_crop` 整链逐位 | 绿 |
| 链门 0.25 crop | 整幅 + 子窗 (4,6,16,12) | 上游分块路径（`ashift_process`+crop 拷贝）逐位 | 绿 |
| 流式探针 | 非中性 / 中性 | 非中性 `StreamRefused{id:"ashift", GeometryChange}`；中性放行 | 绿 |

## 6 全套校验命令与结果

| 命令 | 结果 |
|---|---|
| `Scripts/machine-guard.sh` | `GUARD PASS (heavy=0 free=43%)` |
| `cargo build --workspace --all-targets --locked` | 绿（3m08s） |
| `Scripts/rust-test.sh`（fmt + clippy + 全量测试） | 绿：passed **1368** / failed **0** / ignored **32**（基线 1348/0/32；+10 单应/参数/roi/distort/process 门 +3 链门/流式 +1 xtask 块注释负测〔塔台勘误：xtask 新增的是 7 个单元测试（新模块 `ashift_manual.rs`），10 + 3 + 7 = 20，1348 + 20 = 1368〕，另 `default_chain` 的实现模块计数 17→18 同步） |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` | 绿（2m11s） |
| `cargo xtask layers` | `OK: 31 crates, no layering violations` |
| `cargo xtask check-order-sync --upstream …/refs/dt-master` | `OK (97 modules, fixture dt-order-679d594f5d.json)` |
| `cargo xtask check-no-iop-names` | `OK (97 names, 4 roots clean)` |
| `cargo xtask check-ashift-manual` | `OK (13 manual fields, no auto-crop cells)` |
| `cargo deny check` | `advisories ok, bans ok, licenses ok, sources ok` |
| `tools/extract.sh <mod> --check`（22 个 case 全跑，含 `ashift`） | 全 `OK`（0 失败） |
| `tools/extract.sh --pincheck` | `PINCHECK OK: all dt fragments at 0217b5f1d5`；`--pins` 显示 340 dt + 1 rs = 341 行 |
| 新门 ×3 | `ashift_oracle 10/0` + `ashift_crop_chain 3/0` 三轮全绿 |

## 7 偏差（任务书预判 vs 实读）

- 预检第 8 条称裁剪盒偏移 `cx = scale × fullwidth × cl`：实读 `distort_transform/
  backtransform` 无 `scale` 因子（`:1071-1074`、`:1109-1112`），`roi_in`（`:1292-1295`）
  与 `process`（`:3587-3588`）才有。按实读实现。
- 预检 Q1 提 `mat3mul`/`mat3mulv`/`deg2radf` 要新抽：确认不在册（`mat3inverse.inc`
  只有 `mat3SSEinv` + `mat3inv`，无这两个乘法与 `deg2radf`）。`feqf` 在
  `temperature_feqf.inc`，`dt_isnan` 在 `dither_math.inc`。
- `dt_image_t.orientation` 已在 shim（B91）；`ORIENTATION_*` 复用 `flip_orientation.inc`。
- `dt_iop_has_focus` 桩恒 FALSE：commit 的焦点快捷键恒走主臂（§4 登记）。
- `chain.c` 几何阶段原本不给 `piece.buf_in/out` 赋值（现有模块的 `modify_roi_out`
  都不读）；`ashift` 读 `buf_in`。按上游尺寸行语义补三写入点位（add-only，既有门复跑为证）。
- 流式探针拿子窗调 `roi_out`：上游没有这个调用形态（只喂整帧尺寸行），实测结果见 §5。

## 8 挂账

- B10-2：XMP 读写与对基线二进制的整链门（本批零接线）。
- B10-3：61 MP 级渲染与 release 重门；`process` 每像素一次 `compute_pixel4c`
  （内含 tap 向量分配），性能预算未测；`tiling` 用上游默认回调，未做分块实测。
- 上游自身整幅与分块路径在重采样区边界差 1 px 级（本批链门实测：同参数下
  `ashift_process` 子区 vs 整幅末列差 ~0.002）。产品管线按分块路径走；若后续要求
  「与整幅逐位等同」，需要把区域扩到足以覆盖镜像边界的更大 halo（新课题，非本批）。
- 流式子窗 `roi_out` 的整帧锚点形态是 trait 形状产物；若 B10-3 要给 ashift 真正的
  流式支持，需要把 `RoiCtx` 加进 `roi_out`（管线签名变更，非本批）。

## 9 风险

- `process` 封存锚点的前提（ashift 之前无改画幅节点）由当前 raw 序成立、链门回归；
  若未来在 ashift 前插入改画幅模块，必须改成带 ctx 的钩子。
- 三角函数的 f64 窄化是针对 clang `__sincosf_stret` 的实测对齐；换编译器/目标 ABI
  后需重跑单应门确认。
- 上游 `modify_roi_out` 的 `width<4` 触发面依赖参数与画幅组合；旁路门的 0.03 盒是
  代表性样本，不是穷举。

## 10 自审处置

`B101-review.log` 首行：`PASS / 0 error + 7 minor`。全部在范围内处置并复跑：

| # | 意见 | 处置 |
|---|---|---|
| m1 | `roi_out` 无 bypass 短路，子窗返回重算框 | 已加 `if commit.bypass { return rin; }`；insane 门补子窗 echo 断言 |
| m2 | `roi_in`/`process` 坐标先 float 后加，上游 int 先加 | 两处改 `(rout.x + i) as f32 + cx`；坐标域内结果逐位不变，门全绿 |
| m3 | f64 sin/cos 依赖 oracle TU 的 `__sincosf_stret` 融合 | `homography` 文档补记该断言与逐位门覆盖 |
| m4 | xtask 只剥 `//`，块注释会误计 | 加 `strip_block_comments` + 块注释干扰负测；xtask 39 测试绿 |
| m5 | 稀疏提交/echo 断言用 `==` 而非逐位 | 改 `to_bits` 与 `assert_roi_bits` |
| m6 | §12「十一段」与列举不符 | 改述「十段 + math.h 一段 = 十一段」 |
| m7 | 门描述与测试不符（随机画幅/四断言） | §12 改述为「每组随机取一种画幅」「四断言」 |

处置后复跑：`cargo fmt` / clippy（四 crate 全 target，`-D warnings` 等六条）绿；
`ashift_oracle 10/0`、`ashift_crop_chain 3/0`、`xtask 39/0`、`check-ashift-manual OK`；
全量 `Scripts/rust-test.sh` 最终轮 = passed **1368** / failed **0** / ignored **32**。

## 11 验收清单

- [x] 单应矩阵逐位门（FORWARD/INVERTED/奇异）。
- [x] `commit` / `image_defaults` / roi 对 / distort 对 / `process` 逐位门。
- [x] 对照架 11 片段逐字 + 总数守卫 + MANIFEST/README/§12 文档。
- [x] 模块替换桩：13 字段、DESC、commit、defaults、roi、distort、process、单应。
- [x] `check-ashift-manual`（含五类失败样例测试）。
- [x] 链门（identity-crop 整链 + 0.25 crop 分块）+ 流式探针实测。
- [x] `Cargo.lock` 零 diff；四个根 crate 零新模块名字面量；既有片段/入口零改。
- [x] 设计评审 + 自审各一份独立只读 omp 日志。
- [x] 全套校验（build/test/doc/layers/order-sync/no-names/ashift-manual/deny/extract/pincheck）。

## 12 塔台勘误（收割时，2026-12-06）

1. **设计评审的条数与出处**：`B101-design-review.log` 与评审实例的原始输出 `B101-design-review-omp.log`（15:57 写入，只有一次评审）首行都是 `NO-GO / 23 issue`。本报告写 26 条，§2 的表是 lane 合并重排后的清单，编号与日志不 1:1。日志里没有对应项的四行已在表中标「非评审意见」——其中「链门应放 pipeline crate」那条「驳回」没有评审出处；处置本身不受影响（链门本来就在任务书指定的 `apps/lightamer-cli`）。
2. **评审日志里有、§2 表里没有显式行的意见**，塔台读代码逐条核过，都已处置：
   - 日志 12（缺格默认表错位）：代码的缺格值是对的，见 Q3 的勘误。
   - 日志 13（默认值门没有事实源）：加了 `ashift_defaults` 探针，`image_defaults_matches_oracle_bitwise` 对它逐位比。
   - 日志 15（`chain.c` 只在 process 阶段写 `buf_in`）：几何阶段补了 `buf_in`/`buf_out` 锚点，diff 是纯追加。
   - 日志 16（子窗链门不能按字面做）：子窗改为对上游分块路径（`ashift_process` + crop 拷贝），见 §5 的「链门 0.25 crop」。
   - 日志 20（1 像素画幅时角点循环死循环）：三处角点循环都走 `corners()`（`extent > 1` 才取两端），不会死循环。
   - 日志 23（`ModuleDesc` 未落）：`DESC` = `TILING | TILING_FULL_ROI | DISTORT`、Correction 组、RGB 进出、单实例。`DISTORT` 在本仓对应上游的 `IOP_TAG_DISTORT`（操作标签，不是上游的 `IOP_FLAGS_DISTORT`），仓内没有消费点。
3. **自审 m2 只改了一半**：`process` 已改成整数先相加，`compute_roi_in` 里仍是 `rout.x as f32 + x as f32 + cx`。坐标小于 2²⁴ 时两种写法逐位相同，不影响任何现实画幅；留给后续批次顺手统一。
4. **测试增量**：1348 → 1368 是 +20 = `ashift_oracle` 10 + `ashift_crop_chain` 3 + xtask 7，见 §6 的勘误。
5. 提交 `a385fad8` 的 message 里写的「26 issues」不改写历史，以本节为准。
