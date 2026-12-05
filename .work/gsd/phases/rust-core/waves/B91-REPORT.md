# B9-1 方向与裁剪：flip / crop 转写 + 方向事实 + finalscale 读点

> 状态：设计二审待评审。基线 `f3d54066`（代码 `432265e0` + 报告 `4e42b065` + 台账）；`rust-test.sh` 基线 passed **1285** / failed **0** / ignored **25**。

## 0 结论头

`flip`/`crop` 非界面部分逐行转写进 `lightamer-iop-geom`（~970 行产线），对照架纯追加
23 片段（578 行）+ 3 翻译单元 + 5 探针入口 + `chain.c` 两行表项，`ExifFacts.orientation`
事实链打通，`finalscale` 改读尺寸行（旧字段已删），五样张方向钉死。全套 **1304/0/25**
（基线 1285，+19 = flip 7 + crop 7 + dims 2 + chain 1 + decode 2）。设计四轮收敛
（NO-GO/17 → NO-GO/4 → NO-GO/4 → GO/0）；自审见 §11。整链 `#[ignore]` 门因内存线未跑转塔台。

## 1 设计（先行，Q1–Q6；二审修订版）

实读：上游 `src/iop/{flip,crop}.c` 全文、`image.h:139-155/644-673`、`image.c:1505-1510/2567`、`imageop.c:116-122/2868-2875`、`imageio.c:881-929/1664`、`imagebuf.c:143-242`、`pixelpipe_hb.c:2300-2307/4053-4103`、`pixelpipe_hb.h:377-384`、exif `orientation` 覆写（`exif.cc:2577-2591`）、finalscale.c（无 `modify_roi_out`）@ `0217b5f1d5`；本仓 `lens/mod.rs`、`module.rs:64-283`、`roi.rs`、`image.rs:209-292`、`decode/{exif.rs:50-51,pipe.rs:186-260,image.rs:554}`、`cache.rs:311-331/830-848`、`finalscale/mod.rs:114-327`、对照架 `extract.sh`、`chain.c:18-55/368-417/512-617`、`lib.rs:2057-2130`、`lens_tu.cpp:605`、`dt_shim.h:229-231/839-843/854-862/955-957/999`、`stubs.c:71-88/103-107/203`、`hotpixels_tu.c` rename 先例、`build.rs:8-20/379-380`。

### Q1 转写范围

- flip 片段（`src/iop/flip.c`）：`44-49` 参数+提交（`42` 内省行 carve-out：展开为全局 `dt_module_*` 函数，oracle 零消费者；先例见 hotpixels 范围跳行）、`56-69` 角点帮手、`183-212` backtransform、`214-281` distort 对、`299-313` roi_out、`315-350` roi_in、`354-370` process、`410-425` commit、`427-440` pipe。不抽：`51-54` OpenCL global、`71-111` 元数据（手写 DESC）、`113-141` merge（仅 legacy/迁移用）、`143-181` legacy（B12）、`283-297` distort_mask（vtab 与 Rust trait 皆无槽）、`372-408` OpenCL+global、`442-477` 预设、`479-486` reload 前半由 glue 承担（NULL+启用；`487-508` DB 迁移不转写）、`511+` GUI。
- crop 片段（`src/iop/crop.c`）：`45` MIN_CROP（`43` 内省行 carve-out，同上）、`60-68` 参数、`111-117` 提交、`304-321` _reduce_aligners、`454-464` _get_crop_offset、`466-508` distort 对、`520-577` roi_out、`579-595` roi_in、`597-605` process、`620-659` commit、`716-729` pipe。不抽：`47-58` GUI 枚举（aspect 结构体管线不用）、`119-167` 元数据（手写 DESC）、`169-302` legacy（B12）、`323-453` GUI（_commit_box/_set_max_clip）、`510-518` distort_mask（同 flip 理由）、`607-618` process_cl（OpenCL 不做）、`661-715/730-888` GUI、`889-962` reload（glue：全幅+−1/−1+不启用；usercrop/camera_ratio 不转写见 Q5）、`963+` GUI。
- 共用帮手：`imageio.c:881-929` flip_buffers（新抽）；`dt_iop_copy_image_roi` 经 `dt_shim.h:999` 现成声明复用 highlights TU 定义（`highlights_copy.inc` = `imagebuf.c:143-242` 已在册），cropgeom TU 只调不含，零新行；`image.h:139-155` 方向枚举 + `644-647` orientation 打包同一新 `.inc`（flip TU 含入；`to_flip_bits:650-673` 不抽——无 C 消费者且依赖 `125-135` EXIF 枚举，Rust 转写以 `git show` 为准）；`image.c:1505-1510` sensor ratio（新抽）。
- 尺寸行：`pixelpipe_hb.c:4053-4103` get_dimensions + `2300-2307` _skip_piece_on_tags（新抽）；`is_basic` 复用 `pipe_canvas_pred.inc`（`381-388` 已在册，dims TU 含入，`is_canvas` 未用即弃）；mutex/print/unmuted 零新行（shim 现成：print no-op 宏、mutex 内联真锁、`darktable.unmuted=0`）；`stubs.c` 纯追加三桩：`dt_iop_module_is_skipped` 恒 FALSE、`dt_iop_has_focus` 恒 FALSE（oracle dev `gui_attached==FALSE` 时与上游 `imageop.c:2868-2875` 逐值一致）、`dt_iop_module_modifies_roi_out`（值无关，unmuted=0 使 `:4079-4080` 短路）；`dt_shim.h` 纯追加六字段：`dt_image_t.orientation`（`int`，与 −1/0..7 互通）、pipe `busy_mutex`（`dt_pthread_mutex_t`，探针内 `pthread_mutex_init`，memset-0 非合法初值）+ `iop`/`nodes`（`GList*`，探针建/释）、piece `buf_out`、module `modify_roi_out`（四参 `(self, piece, roi_out*, const roi_in*)`，const 位与 `modify_roi_in` 镜像，见 `iop_api.h:226-243`）；GList 遍历走 shim 宏、建表/释放走 glib（`append/free`）、`length/nth` 沿用桩语义。
- 翻译单元：`csrc/flip_tu.c`、`csrc/cropgeom_tu.c`（`crop_tu.cpp` 被 rawspeed CFA 帮手占；另含入 `pipe_predicates.inc` + `pipe_canvas_pred.inc`，`roi_out:538` 与 `commit:628` 的谓词来源，UPSTREAM_SOURCES 零增）、`csrc/dims_tu.c`（get_dimensions+skip，-w；含入 `pipe_canvas_pred.inc`）；宏 rename（hotpixels 先例）：`process/commit_params/reload_defaults/init_pipe/cleanup_pipe/modify_roi_out/modify_roi_in/distort_transform/distort_backtransform` → `flip_*` / `cropgeom_*`（vtab 名仍 `crop`；static 帮手与 `dt_iop_flip/crop_*_t` 独名免改）；`build.rs` 登两表（VERBATIM_TUS +3、UPSTREAM_SOURCES +N；GLUE 零改，chain.c 已在表内）；`chain.c` 纯追加两行 MODULES（flip/crop，RGB/RGB，out_planes −1，颜色回调复用 gamma 的 RGB 对）+ 新探针（下段）。
- Rust 边界：`run_flip`/`run_crop`（单模块 `run_chain`，PipeType 透传；crop 导出分支靠它）+ `run_flip_crop`（双模块链，Q6）+ `geom_roi_map(name, params, pipe_type, buf_in, buf_out, img_orientation, sensor_w/h, want_out, in_roi)`（探针内跑 commit，`oracle_roi_map` 先例；Roi 出）+ `geom_distort(name, params, pipe_type, buf_w/h, img_orientation, sensor_w/h, back, pts)`（lens_distort 同形；crop distort 的 pipe_type 经 `_get_crop_offset→roi_out` 导出分支）+ `oracle_dimensions(names, blobs, pipe_type, img_orientation, sensor_w/h, width_in, height_in)`（探针内逐模块 commit、逐 piece 置 `enabled=TRUE` + module 置 `iop_order` = 链序（防 `:2300-2306` 全跳过致直通假值）后建 GList 调逐字 get_dimensions，行数组出）。全复用 `OracleError`，`Facts` 不动。NULL+非平凡 image 的 process 路 oracle 不可测（Facts 冻结，恒读 0）→ 测隙声明，改由 Rust commit 单元测试钉 NULL→image 全 8 值映射。

### Q2 钩子怎么落
- 签名：`roi_out(data, rin)`、`roi_in(data, rout, ctx)`、`distort_*(data, pts, ctx)` 按 B9-0；flip roi_in 用 `ctx.buf_out×scale`（上游 `:338-339` 读 buf_out），float→i32 向零截断照抄（`as`；帧远小于 2^31，加 debug_assert）；crop roi_in 用 `ctx.buf_in×scale`，`x += iw*cx` 的 C 语义 = `(rin.x as f32 + iw*cx) as i32` 再 CLAMP 到 `[0, floor]`。
- flip NONE：commit 落数据 `orientation=0`；roi/distort/process 全恒等（process 走 flip_buffers 的 0 分支即 memcpy 形态）；distort 回 `true` 点不动（= 上游返回 TRUE 且不动点）；文档注释写明偏离（上游置 piece 不启用，我方节点恒处理、无启用位）。
- crop 导出分支：commit 从 `kind` 封 `exporting = matches!(Export|Thumbnail)`（finalscale 的 `exporting` 先例，但它只认 Export——此处按上游 `:538` 双认，注释点名差异）；roi_out 与 distort（经 _get_crop_offset 调 roi_out）读数据里的位。focus+basic 臂无对应物（无焦点、无 Basic 变体），恒走主臂（oracle 侧 `has_focus` 恒 FALSE 自洽），文档注记。
- process 缓冲约定：flip 调 flip_buffers 时 wd/ht/fwd/fht 全取 rin 维、stride=bpp*rin.width；SWAP 下输出占位按 rout 维解释（si/sj 交换的自然结果，与上游同一下标数学）；门包含奇数维。crop process = copy_image_roi 逐行转写（三臂：等形快拷/行拷/逐点补零）。
- `process_dims`（B90b M1/M2 落实）：flip 一致式 = 非 SWAP 时 rin 维≡rout 维、SWAP 时 rin W×H≡rout H×W，违者 `RoiMismatch`；crop 允许 rout≠rin（copy 语义），只验维非负 + 平面覆盖；两模块负测各 ≥2（flip：SWAP 维度错配 + 负尺寸；crop：负尺寸 + 平面短缺）。

### Q3 方向事实

- `ExifFacts.orientation: i32`（上游 `img->orientation` 语义：flip bits；`empty()` = −1 NULL；PartialEq/Hash 逐位；`mix_exif` 加 `to_le_bytes` 一行 + cache 键翻转表 11→12——全键换值冷缓存一次，B8-1 先例可接受）。
- 填值：RAW 经 `RawMetadata.orientation`（kamadak 原始 1..8，`image.rs:554` 已有）→ `optics_view` 透传（现为 None）→ `exif_from_optics` 用新 `orientation_to_flip_bits`（`to_flip_bits:650-673` 逐值转写；None→−1 未覆写初值，上游 `image.c:2567` + `exif.cc:2577-2591`；非法值→0）；raster 路 `pipe_image_for_raster` 的 ExifOptics 同映射。flip commit：NULL(−1) → `dt_image_orientation` 式映射（−1→0）；image_defaults = `{orientation: −1}` + enabled（`default_enabled=TRUE`）。
- crop sensor 比输入：RAW 取 `raw.p_width/p_height`（active area = 上游 `imageio_rawspeed.cc:340` 语义）；raster 取 `image.width/height`（上游 `imageio.c:1664` 对一切成功加载置 p=width−crops，栅格 crops 恒 0）。五张 CC0 样张（ARW/RAF/CR3/NEF/DNG 各一）打印 orientation 后钉表，`decode` 加只读元数据测试（不写文件）。

### Q4 门

- flip：process 八方向 × 奇偶尺寸逐位（对 run_flip）；roi_out 全幅/子窗/缩放逐位（geom_roi_map want_out）；roi_in 全幅/子窗/缩放逐位（want_in + buf 行）；distort 对五点正反逐位（geom_distort，含 buf_in 锚）；负测 2（Q2）。
- crop：commit 三臂（sensor 比/rn==0 自由/rd/rn 定比）+ 钳制单元门；roi_out 非导出组 + 导出加对齐组（PipeType::Export/Thumbnail 经 run_crop 的 kind，Full/Preview 走非导出臂）；roi_out/roi_in 各 8 例对 geom（含缩放≠1、子窗、边界钳）；负测 2（Q2）。
- 尺寸行：`oracle_dimensions` 跑逐字 get_dimensions；门三组：flip 交换宽高行、crop 截断行（scale 恒 1.0，如上游 `:4061` 硬编码）；「crop→finalscale scale 0.5」改归 forward 门（`final_out` scale 0.5 经 geom want_in 逐节点反推 + finalscale roi_in 探针对 `chain::forward`）——任务书 §23「尺寸行探针 scale 0.5」按此重解释，偏差登记。finalscale 在 MODULES 无行——它无 modify_roi_out（上游默认恒等 `imageop.c:116-122`），探针内给它挂恒等 roi_out，注释写明。

### Q5 默认值与机内画幅（偏离登记全表）

- crop image_defaults = 全幅盒 (0,0,1,1) + ratio −1/−1 + 不启用。usercrop = DNG DefaultUserCrop（`dt_boundingbox_t`，raw 厂商裁切预载）：我方无 DNG opcode/usercrop 事实源，恒全幅；camera_ratio 自动启用整段不转写（归 C-0）。
- flip `reload_defaults` 后半 DB 迁移（`flip.c:487-508` legacy+SQL）不转写，恒 `{−1}` + 启用。
- flip NONE 上游置 `enabled=FALSE`（`:423-424`），我方无启用位、恒等处理（Q2 口径）。
- crop focus+basic 臂（`:628-635`）恒走主臂（oracle 侧 has_focus 恒 FALSE 自洽）。

### Q6 两个模块上链

- 新 `apps/lightamer-cli/tests/geom_gate.rs`：`flip→crop` 两节点真模块链经 `Pipe::render()`（scale 1.0）：全幅 final_out 一跑 + 子窗 final_out 一跑（底缓冲裁切走到）；像素对 `run_flip_crop` 同参数逐位等。另 forward 门（Q4 scale 0.5 组）覆盖缩略图/预览。本批证明「下游 ROI 与上游一致」的前半：我方钩子≡对照架逐字函数；后半（对基线二进制 ROI 日志）归 B9-2。

## 2 评审意见 → 处置

一审 `B91-design-review.log` 首行：`NO-GO / 17 issue`（M1–M5 + m6–m17）。逐条处置如下，设计节已按处置改完（二审修订版）。

| # | 评审意见 | 处置 |
|---|---|---|
| M1 | `highlights_copy.inc` 双含则重复定义；`copy_by_size` 在 stubs.c | 收并收窄：`dt_shim.h:999` 现成声明 + highlights TU 定义，cropgeom TU 只调不含，零新行（设计 Q1 已改述） |
| M2 | crop 缺 `init/cleanup_pipe`（`:716-729`），vtab 必填槽 | 全收：补抽 `716-729`（行号已实核）；`323+ GUI` 改 carve-out 枚举 |
| M3 | `oracle_dimensions` 缺 params + pipe_type，data 空指针必崩 | 全收：签名加逐模块 blobs + pipe_type（+ img_orientation/sensor），探针内先 commit |
| M4 | scale 0.5 门与 get_dimensions scale 硬编码矛盾 | 全收：第三组改归 forward 门；任务书 §23 重解释，偏差登记 |
| M5 | 缺 `has_focus` 桩 + `is_basic` 谓词 | 全收：stubs.c 追加 has_focus 恒 FALSE（= 上游 gui 未附着值）；is_basic 新 `.inc` dims TU 专消 |
| m6 | distort_mask 两处未定；OpenCL 被冒名 GUI；flip 行号截断 | 全收：补三行不抽注记；flip 改 `372-408` |
| m7 | mutex/print/unmuted 零新行即可，桩计划位置写错 | 全收：改述 + stubs.c 追加三桩（is_skipped/has_focus/modifies_roi_out） |
| m8 | GList 表述不精确 | 全收：改述等价句 |
| m9 | build.rs 多算一表 | 全收：改两表 |
| m10 | TU 符号重命名未规定 | 全收：补 rename 清单（`flip_*`/`cropgeom_*`，vtab 名仍 `crop`） |
| m11 | to_flip_bits 无消费者 | 全收→二审 R3 推翻：改不抽（选项 B），Rust 转写以 `git show` 为准 |
| m12 | 探针形态欠规定 + NULL 路测隙 | 全收：补两探针标量清单 + 探针内 commit；测隙声明 + Rust commit 单元测试钉 8 值 |
| m13 | orientation 无 tag 臂未定 | 全收：None→−1 |
| m14 | Q5 偏离登记不全 | 全收：补三行 |
| m15 | 行数头错 | 全收：删计数 |
| m16 | process_dims + 负测缺席 | 全收：补一致式 + 每模块 ≥2 负测 |
| m17 | “roi_in 前推反推”措辞矛盾 | 全收：改 roi_out/roi_in 各 8 例 |
+
二审 `B91-design-review.log`（`--- second round ---`）：`NO-GO / 4 issue`（R1–R4；一审 17 条确认全落地）。逐条处置如下，设计节已按处置改完（三审修订版）。
+
| # | 评审意见 | 处置 |
|---|---|---|
| R1 | shim `dt_image_t` 缺 `orientation`，flip TU 编不过 | 全收：`dt_shim.h` 加 `int orientation`（与 −1/0..7 互通；enum 后含故字段不用枚举类型） |
| R2 | dims TU + crop distort 缺 5 处 shim 字段 | 全收：shim 追加 pipe `busy_mutex`（探针内 `pthread_mutex_init`）+ `iop`/`nodes`、piece `buf_out`、module `modify_roi_out` |
| R3 | `to_flip_bits` 依赖 `125-135` EXIF 枚举，`.inc` 编不过 | 全收：m11 选项 B——不抽 `to_flip_bits`，Rust 转写以 `git show` 为准 |
| R4 | `is_basic` 已在 `pipe_canvas_pred.inc`，新 `.inc` 重复 | 全收：dims TU 含入现成 `pipe_canvas_pred.inc`，删新 `.inc` 计划 |
+
三审 `B91-design-review.log`（`--- third round ---`）：`NO-GO / 4 issue`（S1–S4；R1–R4 确认落地，R2 半落地见 S3）。逐条处置如下，设计节已按处置改完（四审修订版）。
+
| # | 评审意见 | 处置 |
|---|---|---|
| S1 | 内省行双含则 `dt_module_*` 重复定义 | 全收：flip 改 `44-49`、crop 改 `45`，carve-out 注记（hotpixels 跳行先例） |
| S2 | cropgeom TU 缺谓词 `.inc`，链接不过 | 全收：cropgeom TU 含入 `pipe_predicates.inc` + `pipe_canvas_pred.inc`（UPSTREAM_SOURCES 零增） |
| S3 | `modify_roi_out`“同签”失实（const 镜像） | 全收：改述四参全签名 + `iop_api.h:226-243` 出处 |
| S4 | dims 探针置位未规定，零初值全跳过测假值 | 全收：探针内置 `enabled=TRUE` + `iop_order` = 链序 |

## 3 对照架新增

清单 307 → 330（+23 行：`flip` 11、`cropgeom` 10、`dims` 2），`--pins`/`--pincheck` 全绿。
新 `.inc` 23 个、578 行（`wc -l`），全部大括号配对核过；`--check` 三模块全绿（§7）。

| dest | 上游范围 | 行 | 内容 |
|---|---|---|---|
| `flip_types.inc` | flip.c 44-49 | 6 | 参数 + 提交体 |
| `flip_corners.inc` | flip.c 56-69 | 14 | get_corner/adjust_aabb |
| `flip_backtransform.inc` | flip.c 183-212 | 30 | backtransform |
| `flip_distort.inc` | flip.c 214-281 | 68 | distort 对 |
| `flip_roi_out.inc` | flip.c 299-313 | 15 | roi_out |
| `flip_roi_in.inc` | flip.c 315-350 | 36 | roi_in |
| `flip_process.inc` | flip.c 354-370 | 17 | process |
| `flip_commit.inc` | flip.c 410-425 | 16 | commit |
| `flip_pipe.inc` | flip.c 427-440 | 14 | pipe |
| `flip_buffers.inc` | imageio.c 881-929 | 49 | dt_imageio_flip_buffers |
| `flip_orientation.inc` | image.h 139-155,644-647 | 21 | 方向枚举 + dt_image_orientation |
| `cropgeom_types.inc` | crop.c 45,60-68,111-117 | 17 | MIN_CROP + 参数 + 提交体 |
| `cropgeom_reduce.inc` | crop.c 304-321 | 18 | _reduce_aligners |
| `cropgeom_offset.inc` | crop.c 454-464 | 11 | _get_crop_offset |
| `cropgeom_distort.inc` | crop.c 466-508 | 43 | distort 对 |
| `cropgeom_roi_out.inc` | crop.c 520-577 | 58 | roi_out |
| `cropgeom_roi_in.inc` | crop.c 579-595 | 17 | roi_in |
| `cropgeom_process.inc` | crop.c 597-605 | 9 | process |
| `cropgeom_commit.inc` | crop.c 620-659 | 40 | commit |
| `cropgeom_pipe.inc` | crop.c 716-729 | 14 | pipe |
| `cropgeom_sensor.inc` | image.c 1505-1510 | 6 | sensor ratio |
| `dims_get.inc` | pixelpipe_hb.c 4053-4103 | 51 | get_dimensions |
| `dims_skip.inc` | pixelpipe_hb.c 2300-2307 | 8 | _skip_piece_on_tags |

翻译单元：`csrc/flip_tu.c`、`csrc/cropgeom_tu.c`、`csrc/dims_tu.c`（VERBATIM_TUS +3；
`build.rs` UPSTREAM_SOURCES +23；GLUE 零改）。`chain.c` 纯追加两组 MODULES 行（声明 + 表项，RGB/RGB，
carried width）；`oracle_abi.h` 追加 `oracle_dims_row` + 5 探针声明；`dt_shim.h`
追加 6 字段 + `CLAMPF` + 3 桩声明，另 `dt_pthread_mutex_t` typedef 前移（内容逐字节同，
pipe 嵌 `busy_mutex` 必须先声明——shim 唯一非纯追加处）；`stubs.c` 追加
skipped/has_focus/modifies 三桩。
Rust 边界（`lib.rs` 纯追加）：`run_flip`/`run_crop`/`run_flip_crop`、`flip_roi_map`/
`crop_roi_map`、`flip_distort`/`crop_distort`、`dimensions` + `FlipParams`/`CropParams`/
`DimsRow`/`DimsStage`，复用 `OracleError`，`Facts` 零改动。`README.md` + `MANIFEST.md` 纯追加。

## 4 转写要点与偏离

### flip（`modules/flip/mod.rs`，~450 行）

- commit：NULL → image（NULL 再 →NONE），缺 cell = NULL；越界 i64  typed 拒绝。
- roi_in 读 `ctx.buf_out×scale`（上游 `:338-339` 读 buf_out），float→i32 向零截断。
- process：`flip_buffers` 下标数学与 C 逐项对过，输出改像素坐标走步幅（C 紧凑假设在我方
  plane 下不成立；等价性由奇偶门钉死）。
- distort 回 `true` 点不动当 orientation==0（= 上游返回 TRUE 且不动点）。
- **偏离 D-F1**：NONE 上游置 piece 不启用，我方无启用位、恒等处理（文档注释在位）。
- **偏离 D-F2**：`reload_defaults` 后半 DB 迁移不转写，恒 `{−1}` + 启用。

### crop（`modules/crop/mod.rs`，~520 行）

- commit：`CLAMPF` 照抄三元链（NaN → mn，不用 `f32::clamp`）；三条比例臂；sensor 比
  RAW 取 `raw.p_width/p_height`、raster 取帧尺寸；`exporting = Export|Thumbnail`（与
  finalscale 只认 Export 的差异已注释）。
- roi_out：`(int)` 截断 + `MAX(0/4)` 照抄；**导出分支只做 aligner 余数修剪**（上游
  `:551-558` 的 width/height 只喂调试打印——任务书 D2 勘误，照抄实读）。
- roi_in：`(x as f32 + iw*cx) as i32` + CLAMP 到 `[0, floor]`；读 `ctx.buf_in`。
- distort 经 `_get_crop_offset` 重放 roi_out（含导出分支），`≤0` 双零回 true 不动点。
- process：`copy_image_roi` 三臂逐行（等形快拷/行拷/逐点补零），偏移走 i64（C int
  在极端 roi 下 UB，我方全定义）。
- **偏离 D-C1**：focus + basic 臂恒走主臂（无焦点、无 Basic 变体）。
- **偏离 D-C2**：`usercrop` 预载恒全幅（无 DNG 事实源）；camera-ratio 自动启用不转写（C-0）。

### 标志位对照（上游 → 我方 DESC）

| 上游位 | flip | crop | 我方 | 去向 |
|---|---|---|---|---|
| ALLOW_TILING | ✓ | ✓ | TILING | 设 |
| TILING_FULL_ROI | ✓ | ✓ | TILING_FULL_ROI | 设 |
| ONE_INSTANCE | ✓ | ✓ | `HistoryKeys.multi_instance=false` | 设（反面） |
| DISTORT tag | ✓ | ✓ | DISTORT | 设（tag 来源） |
| UNSAFE_COPY | ✓ | — | 无对应位 | 不设 |
| GUIDES_WIDGET | ✓ | ✓ | 无对应位（界面） | 不设 |
| GUIDES_SPECIAL_DRAW | — | ✓ | 无对应位（界面） | 不设 |
| ALLOW_FAST_PIPE | — | ✓ | 无对应位 | 不设 |
| CROP_EXPOSER | — | ✓ | 无对应位（界面） | 不设 |
| CROPPING tag | — | ✓ | 无对应位 | 不设 |
| BASIC 技术主组 | ✓ | ✓ | `ModuleGroup::Base` | 主组映射（无 Technical 变体） |

### 事实与读点

- `ExifFacts.orientation: i32`（flip bits，−1 空值）+ `empty/eq/hash` + `mix_exif` 一行 +
  cache 翻转表 11→12（全键换值冷缓存一次）；RAW 经 `RawMetadata.orientation` 透传，
  raster 经 `read_exif` 同映射；`orientation_to_flip_bits` 逐值转写（None→−1，非法→0）。
- `finalscale`：`roi_in` 改读 `ctx.buf_in`，commit 的 `buf_in` 字段在 forward 门绿后删除
  （验证 → `dims_oracle::forward_threads_scaled_final_out_through_crop_and_rescale`）。
- highlights/cacorrect/lens：保持封存尺寸 + 注释（分列 4.0/5.0/13.0，均排在 flip/crop
  之前；预裁剪缺口 B 时再换）。

## 5 样张方向表

`decode --dump` 实测（只读元数据）→ flip bits；`decode` 的 `sample_orientations_pinned` 钉死：

| 样张 | 原始 EXIF | flip bits | 说明 |
|---|---|---|---|
| 7RM5-LosslessCompressedLarge.ARW | 1 | 0 | 正向 |
| DSCF0021.RAF | 1 | 0 | 正向 |
| Nikon_Z8_raw_14_bit_lossless_compression.NEF | 1 | 0 | 正向 |
| 5G4A9394-compressed-lossless.DNG | 1 | 0 | 正向 |
| ColorChecker.ARW | 8 | 6 | CCW 90（RotateCCW = FLIP_X\|SWAP） |
| IMG_4276.CR3 | — | — | 本机 rawspeed 无解码器，任务书的 CR3 位由 ColorChecker.ARW 顶替（D10） |

## 6 门用例表

| 用例 | 输入 | 期望 | 结果 |
|---|---|---|---|
| flip process 八方向 × 奇偶 | 64×48/63×47/65×48/64×47 图案帧，方向 0..7 | 对 `run_flip` 逐位等 | 绿 |
| flip roi_out | 全幅/子窗/×0.5 四例 × 8 方向 | 对 `flip_roi_map` 逐字段等 | 绿 |
| flip roi_in | 全幅/子窗/×0.5 四例 × 8 方向 + buf 行 | 对 `flip_roi_map` 逐字段等 | 绿 |
| flip distort 正反 | 五点 × 8 方向 × 正反 + ran 位 | 点逐位等 + ran 一致 | 绿 |
| flip commit | NULL × image −1..7、显式 −1..7、缺 cell | 映射与穿透 | 绿 |
| flip 负测 | SWAP 维度错配、负尺寸、奇数点 | `RoiMismatch`×2 + distort false | 绿 |
| crop commit | 钳制越界盒、sensor/自由/定比三臂、四 kind、raster | 字段逐值 | 绿 |
| crop roi_out | 8（盒×比×kind）× 全幅/子窗/×0.5 | 非导出 + 导出对齐逐字段等 | 绿 |
| crop roi_in | 8（盒×比×kind）× 前推/子窗/×0.5 | 对 `crop_roi_map` 逐字段等 | 绿 |
| crop distort 正反 | 五点 × 8 例 × 正反 + ran 位 | 点逐位等 + ran 一致 | 绿 |
| crop process | 全幅/1-4/偏心/小窗四盒 | 对 `run_crop` 逐位等 | 绿 |
| crop 负测 | 负尺寸、平面短缺 | `RoiMismatch`×2 | 绿 |
| dims 交换截断 | flip(5)→crop quarter 链 | 行逐字段等 + 末尺寸 | 绿 |
| forward scale 0.5 | crop 半幅→finalscale，终区 ×0.5 | 逐节点 input/output 等 | 绿 |
| chain 全幅+子窗 | flip→crop 经 `render()` | 全幅逐位 + 子窗 rect 逐位 | 绿 |
| 样张方向 | 五样张 + 映射表 | raw/bits 钉死 | 绿 |

## 7 全套校验

| 命令 | 结果 |
|---|---|
| `Scripts/machine-guard.sh` | GUARD PASS（heavy=0，free=64%） |
| `cargo build --workspace --all-targets --locked` | 0 警告 0 错误（中途修：ExifFacts 字面量 5 处、clippy 20+ 处、fmt 一轮） |
| `Scripts/rust-test.sh` | fmt OK + clippy-clean + **1304/0/25**（基线 1285/0/25；+19 = flip_oracle 7 + crop_oracle 7 + dims_oracle 2 + flip_crop_chain 1 + exif_facts 2；11m28s） |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` | 零警告 |
| `cargo xtask layers` | 31 crates OK |
| `check-order-sync --upstream refs/dt-master` | 97 modules OK |
| `cargo xtask check-no-iop-names` | 4 roots clean |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `extract.sh {flip,cropgeom,dims} --check` + `--pincheck` | 23 OK + PINCHECK OK（`LIGHTAMER_DT_REF=refs/dt-master`） |
| 新门各三遍 | flip 7/7 ×3、crop 7/7 ×3、dims 2/2 ×3、chain 1/1 ×3、decode 9/9 ×1（样张 IO 只一遍） |
| `lens_gate` / `develop_gate`（`#[ignore]`）| 未跑：free=65% 过线但 swap used=9.04GB ≥ 8.5GB（B9-0b 同款三量卡线）；未重试、未杀进程 |
| `git diff Cargo.lock` | 空（cli 未加 dev-dep；链门落 pipeline/tests 即为此） |

## 8 偏差

| # | 任务书预判 | 实读源码 | 影响 |
|---|---|---|---|
| D1 | §1.1：枚举 `image.h:141-153`、`dt_image_orientation` `:644-648` | 枚举 `:139-155`（`$DESCRIPTION` 行计入），函数 `:644-647` | 行号对齐；抽取范围按实读 |
| D2 | §12：导出分支“按较长边强行比例” | `crop.c:551-558` 的 width/height 只喂 `:569-576` 调试打印，roi 只被 aligner 余数（`:560-568`）修剪 | 大项：转写照抄实读（长边 locals 不 port，注释在位）；门只钉修剪行为 |
| D3 | §5：帮手行 `:57-181` 含 backtransform | `backtransform` 在 `:183-212`，范围外 | 行号对齐；抽取 `183-212` |
| D4 | §14：`legacy_params` `:169-303` | 止于 `:302`（`}`），303 是空行 | 行号差一；不抽结论不变 |
| D5 | §17：“现状 18 个模块” | 18 = `extract.sh` case 数；`chain.c` MODULES 只有 11 行 | 口径澄清：本批 +3 case（→21）、+2 vtab 行（→13） |
| D6 | §23：finalscale 读点 `finalscale.c:125-149` | `modify_roi_in` 通体 `:96-157`（buf_in 读点散见 `:125-149` 与 gui 臂）；125-149 是读点主体 | 实质一致；转写覆盖全函数语义（除 gui 臂既有偏离） |
| D7 | §1.3 的 legacy 20.0 vs 夹具 jpg 28.0 | 两表并存：legacy 表（`iop_order.c:104`）20.0，v5 JPG 表 28.0/tie 19 | 非偏差：任务书指 legacy 表，我方 DESC 用 v5 双表（与桩一致） |
| D8 | §23：“尺寸行探针 scale 0.5” | `get_dimensions:4061` 硬编码 scale 1.0，探针产不出 ×0.5 行 | 重解释：×0.5 覆盖改归 forward 门（设计 M4，二审确认） |
| D9 | Q6：链门放 `apps/lightamer-cli/tests/` | cli 直引 oracle 要加 dev-dep → `Cargo.lock` 必变，撞 §0.3 零 diff 红线 | 落位改 `crates/lightamer-pipeline/tests/flip_crop_chain.rs`（同覆盖：`render()` 全幅+子窗逐位） |
| D10 | Q3：五张样张含 CR3 | 本机 rawspeed 无 CR3 解码器（`decode --dump` 拒收） | 第五钉改 ColorChecker.ARW（raw 8 → bits 6，全表唯一非零样） |
| D11 | §6：flip distort `x = buf_in.width − x` | 实为 `x = buf_in.width − points[i]`（读原数组；`y` 同理读 `points[i+1]`） | 等价（写回在循环末）；转写读 pair 原值，逐字形 |

## 9 挂账

1. **带 crop 的链走流式入口即 `StreamRefused(GeometryChange)`**（B9-0 既有行为，§9 第 3 条延续）：crop
   是收缩腿，流式渲染收缩链待产品需求立项。归 B9-2（接线时裁：engine 是否把 crop 链导向整帧入口）。
2. **NULL + 非平凡 image 的 `process` 路无 oracle 门**（`Facts` 冻结，chain 内 image 恒 0）：现由 Rust
   `commit` 单元测试钉 8 值映射；`Facts` 解冻或旁路方案出现时补 oracle 门。
3. **预裁剪缺口 B**：highlights/cacorrect/lens 保持封存尺寸（§4 注记），`rawprepare` 收缩链上已与
   `buf_in` 分叉（B9-0 §9 第 1 条）；预裁剪立项时三模块同批换读 `ctx`。
4. **对基线二进制的 ROI 日志**（B9-2）：本批只证到“我方钩子 ≡ 对照架逐字函数”，整链门与演示归 B9-2。
5. **B9-0 §9 第 2/4 条**（`clip&zoom` 缺口、`render_empty` 空链语义）归属不变，不在此列。

## 10 风险

- `lens_gate`/`develop_gate` 整链 `#[ignore]` 门若因内存线未跑：100MP 分块 + 收缩腿交互未经实测
  （B9-0b 同款残留）；小帧链门（64×48）只证单 tile 路。
- `dims` 探针的 glib 建表：`g_list_append/free` 走真 glib（已链接），`length/nth` 走桩；布局一致
  （data/next/prev 同序）已核，但跨分配器语义只被本批三组门覆盖。
- 缓存冷启动：`mix_exif` 加 orientation 全键换值一次（B8-1 先例）；旧缓存整体失效，重算一轮。
- 翻译单元内的 `static _Thread_local` dev/module：与 cacorrect/lens 探针同形；并行跑门已 ×3 无抖动。

## 11 自审处置

`B91-review.log` 首行：`PASS / 0 error + 3 minor`（静态比对 + `diff -q` 逐字节核 23 片段，未跑测试；复审日志原文不改）。

| # | 自审意见 | 处置 |
|---|---|---|
| M1 | `dt_pthread_mutex_t` typedef 前移非纯追加，§3/README 未登记 | 收：§3 补搬移注记，README 改“除此搬移外 append-only” |
| M2 | `dims_tu.c` 的 `fail:` 路漏已提交阶段的 `cleanup_pipe`（错误路泄漏） | 收：加 `built` 计数 + fail 路 cleanup 循环（代码修，见下复验） |
| M3 | (a) §1 称 `run_flip` kind 透传，实为固定 Full；(b) §3 称 chain.c“两行”实为声明+表项两组 | 收：(a) §1 设计行保留原文（评审基线），此处勘误——`run_flip` 固定 `PipeType::Full`（flip 不读 pipe type，正确），`run_crop`/`run_flip_crop` kind 透传；(b) §3 已改“两组 MODULES 行” |

复验（M2 改 C 后）：`cargo build --locked -p lightamer-oracle` 绿；`dims_oracle` 2/2 ×2、
`flip_crop_chain` 1/1 ×2、`flip_oracle`/`crop_oracle` 7/7 复绿；终轮全套见 §7（已含本修，1304/0/25）。

## 12 验收清单

- [x] 两个模块的 `commit`/`roi_out`/`roi_in`/`process` + 对照架逐位门（flip 八方向、crop roi 8+8 例）
- [x] 方向事实（`ExifFacts.orientation` + 填值 + `mix_exif` + 样张表）+ `finalscale` 改读尺寸行
- [x] 设计评审 GO（四轮：NO-GO/17 → NO-GO/4 → NO-GO/4 → GO/0，全处置）
- [x] 对照架纯追加（`--check` + `--pincheck` 全绿为证）+ 文档纯追加（README/MANIFEST/ORACLE-BASELINE/crates）
- [x] 全套校验逐项有真实命令与结果（§7；整链 `#[ignore]` 门按内存线跑或如实记未跑）
- [x] 自审 PASS/0E+3M 处置闭环（§11）
- [x] 临时清理 + 提交（`refs #32`，不 push）
