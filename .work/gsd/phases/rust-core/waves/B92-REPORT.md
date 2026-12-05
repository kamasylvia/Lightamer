# B9-2 接线：引擎终帧 + XMP/整链门 + ROI 日志门 + 裁剪演示 + 搬家

> 状态：收口。基线 `14675dd7`（台账 `8bdfdf33` 只动文档）；`rust-test.sh` 基线 passed **1304** / failed **0** / ignored **25**。

## 0 结论头

引擎经 `final_frame_for` 取尺寸行终帧（落原点），流式拒绝带帧/上限上下文；XMP `Flip(from_bits)`/`Crop(v3)` + 探针 `--flip/--crop` 落地；
22MP 五变体对基线二进制四门全绿（通道差 ~1e-8），ROI 日志门五变体逐字段等，裁剪演示四尺寸手算全中，两真模块门搬入 cli tests。
全套 **1317/0/29**（基线 1304/0/25）。设计八轮收敛（NO-GO/16→/13→/5→/9→/6→/9→/3→GO/4）；自审 PASS/0E+4M 全处置（§12）。
61MP 四门因 swap 线未跑转塔台（§10.1）。

## 1 设计（先行，Q1–Q6；七审修订版）

实读：本仓 `engine/render.rs:115-123(pipe_kind)/818-1204/1264-1392/2916`、`pipeline/{chain.rs:164-270,render.rs:230-260/383/406-520,stream.rs:404-712/1380-1430}`、
`cli/{xmp.rs:88-115,develop_probe.rs:30-305,main.rs:55-70/558-578,lens_demo.rs:190}`、`develop_gate.rs:88-231`、`lens_gate.rs:112-178`、`raw_input.rs:45-51`、`exif_facts.rs:220-224`、
`geom/{flip:61-67 DESC/130-165 roi_in,crop:79-85 DESC/199-235 roi_out/390-430 commit}`（flip 16.0、crop 24.5、finalscale 69.4）、
`dims_oracle.rs`、`flip_crop_chain.rs`、`finalscale_render.rs:15-35`；上游 @ `0217b5f1d5` 经 spike `refs/dt-master`：
`flip.c:42-49/410-425`、`crop.c:43(v3)/60-68/304-321/520-577/620-659/899-960`、`image.h:125-155/644-673`、`darktable.c:2950-2958`、
`pixelpipe.h:34-38`、`pixelpipe_hb.c:129-210(dt_print_pipe_ext)/2300-2306/2399-2496/2575-2583`、`imageop.c:245/4714-4722`、`image.c:1291-1344`。

### Q1 引擎取终帧

- 管线 `chain.rs` 加 `pub fn final_frame_for<L: ModuleLookup>(lookup: &L, nodes: &[PipeNode], image: &ImageInfo, kind: PipeKind, base: &GeomRoi) -> Result<GeomRoi, ChainError>`：
  scratch `PipeState::from_image`→`build_chain`→`dimensions`→末条 `buf_out` **落原点** `(0,0,w,h,scale)`（空链同样落原点：生产 base 恒原点帧，防未来非原点输入）。
  落原点是渲染坐标要求：dims 末条带输入相对偏移（如 `(12,16,24,32)`），直用会经 crop `roi_in` 双加偏移（B9-1 `flip_crop_chain.rs:160-166` 同断）；上游递归亦要 `(0,0,w,h)`。
  `lens_demo` 传 `None,None`（无几何腿，终帧恒等于输入帧，自建 `final_out` 保留）；`ca_demo` 自有 chain，显式排除。
- `final_roi_for` 保留作 base 构造器（fallible extent→Roi 不动）；kind 经 `kind.pipe_kind()`（`:115-123`，crop exporting 分臂所系）。
  失败 typed 透传（错串比 `render` 内少 `render chain: ` 前缀，`pipeline/render.rs:237`）→ `failed_delivery`。
- 二次提交代价：commit 无像素分配（lens 有小量表查分配，DB 句柄进程单例），可接受。
- 路由口径声明不变：`:1038-1044` 仍按输入尺寸送流式；crop 大入小出被保守送流式→拒→败（缺口，与 Q2 后两项并列）。
- 下游核（全输出驱动）：整帧 `:1145-1152`、流式 `:1284/:1365` 皆读输出 extent；`RenderDelivery` 只带像素 + 记录。
- 方向门：`ColorChecker.ARW`（EXIF 8→bits 6，门内断言 EXIF==8；9568×6376→转置终帧 `6376×9568`）61 MP `#[ignore]` + 内存线；22 MP 显式方向覆盖由 Q3 门 flip 1/5 承担。

### Q2 流式入口与几何腿

- `plan_stream` 的 `frame` = `req.final_out`（输出空间，`stream.rs:1419-1424`）。`admit`（`:499-569`）四臂：
  16/32 growth 等式、全帧 growth 对齐 + `contains`、overlap（`check_overlap_covers`）、stats-proxy/empty 跳过。
- `flip` 非 SWAP（0-3）：中心探针为不动点，全帧恒等 → **放行**（分轴偶前提：FLIP_X/180 需 `(W-s)` 偶、FLIP_Y/180 需 `(H-s)` 偶，
  NONE 无要求；64×48/5760×3840 + 16/32 双偶满足；奇则整除失配拒。假 mirror 测试定 orientation=2 水平翻转）。
  SWAP（4-7）：探针跨输入/输出空间 + 全帧 `contains` 转置失配 → **`StreamRefused(GeometryChange)`**（`W≠H` 前提；方帧转置自重合可放行，门/测皆非方帧）。
  `crop` 一律拒绝（帧 >32 前提，门/测皆大帧）：恒等盒走 rout 逃逸臂（探针区 `roi_out` 落原点外，`stream.rs:703-710`，rin 臂反通过）、
  非恒等盒多走 rin 臂（机制注记；测试只断言 id + `GeometryChange`，不断言 detail 串）。
  flip(16.0) 排 crop(24.5) 前，SWAP flip+crop 链归因 id=`flip`。
- 契约不动。`:1337` `Err(err)` 臂对 `StreamRefused` 包装上下文（wanted 帧 WxH/字节 + 输入帧越整帧上限）：`final_out` 与
  `guard.max_frame_bytes()` 在臂内均可达，**零结构体改动**。
- 测试：`stream.rs` 假两法（mirror 放行：96×64 + 64×49 证分轴；65×48 拒；swap/shrink 拒绝由既有 `geometry_changing_modules_refuse_streaming` 覆）；引擎假收缩模块钉理由含模块名 + 帧/上限数字；
  `apps/lightamer-cli/tests/geom_stream.rs` 真模块归因（`plan_stream` 直调）：SWAP→id `flip`、crop→id `crop`、非 SWAP 放行（orientation=1 与 2 各一，覆 W/H 双轴）。
- 缺口登记：几何腿流式渲染、超限几何链回落整帧（100 MP 级；A7R5 整帧约 0.96 GB/面上限约 2 GB，走整帧）。

### Q3 XMP 与整链门

- `FlipParams::from_bits(u32)`（`horizontal()` 留；v2/u32 LE 对 `flip.c:42-49`）；新 `xmp::CropParams{cx,cy,cw,ch:f32,ratio_n,ratio_d:i32}`，
  `operation="crop"`/`modversion=3`/`encode_le` 24 字节 LE（序对 `crop.c:60-68`，`INTROSPECTION(3,..)` 在 `:43`）。
  与 `oracle::CropParams` 同形双存：Q6 搬家后同 cli tests crate 内全路径引用 + 同步纪律（改一处必对另一处，源皆 `crop.c:60-68`）。
- `ProbeRequest` 加 `flip: Option<u32>`、`crop: Option<xmp::CropParams>`；`None` = 不插该节点；转换：flip→`{"orientation":int}` 单 cell，
  crop→六 cells（`cx/cy/cw/ch` float + `ratio_n/ratio_d` int；钳制归 commit，`crop/mod.rs:399-404`）。
  前提：样张 EXIF orientation==1（NONE），故基线缺 flip 条目 ≡ autodetect→NONE→disabled（`flip.c:418-424`）≡ 我方缺节点；门内断言该前提。
  `chain(image,with_lens,with_gamma,flip,crop)`，lens 位后插 `flip`→`crop`→`colorin`（16.0/24.5/28），`run()` 的 `final_out` 改走 Q1 helper（kind=`PipeKind::Export`，V4 修剪所系；demo 同）。
  纹波：`main.rs:571` + `develop_gate.rs` 3 构造 + `lens_gate.rs` 3 构造 + `develop_probe.rs` 4 单测调用 + 1 产线调用(`:272`) + `lens_demo.rs:190` + HELP `:66`。
  `main.rs`：`--flip N`（N∈0..=7，0=恒等直通，门不用）/`--crop cx,cy,cw,ch[,n,d]`（缺省 n/d=-1/-1）进 `check_only` + dispatch（`:558-578` 体例）；
  非法 typed 拒绝；`crop-demo` 加 match 臂 + HELP 行 + `check_only`。
- 门内 `write_flip_crop_xmp`（`lens_gate.rs:112-119` 体例）：按变体写 Flip/Crop 条目 + XMP 显式参数位；+lens 变体加第三条目 `LensParams::auto_lensfun()`
  （lens 缺省禁用：`imageop.c:245` 默认 FALSE + `lens.cc` 无 override，无条目即 disabled 必分叉）。
- 自由裁剪盒 = `(0.25,0.25,0.75,0.75)` ratio `-1/-1`（默认；aligner 恒 exact=false，无修剪，见 Q5b）。
- 22 MP 门（新 `flip_crop_gate.rs`，`#[ignore]`、空闲 ≥55% 即跑、单线程；样张 `5G4A9394-compressed-lossless.DNG` 5760×3840；`with_gamma=false`）：
  flip 1、flip 5、自由裁剪、flip5+crop、flip5+crop+lens（组合变体 flip pin 5）；期望出图尺寸：flip1 `5760×3840`、flip5 `3840×5760`、
  crop `2880×1920`、flip5+crop `1920×2880`、flip5+crop+lens `1920×2880`（lens 无 roi_out 恒等过；先断言我方与基线尺寸相等）再比像素。
  基线沿 `lens_gate::run_baseline` 体例；每测试函数一对 prefs（首跑前/末跑后，monotonic 前例）。
- A7R5 61 MP 四变体（样张 pin `7RM5-LosslessCompressedLarge.ARW`，EXIF 1；flip 5、自由裁剪、flip5+crop、flip5+crop+lens）另立 `#[ignore]` 门 + 内存线
  （flip 1 非 SWAP 同尺寸由 22 MP 覆，61 MP 聚焦几何变更；ColorChecker EXIF 8 与 EXIF==1 前提冲突，不得误选）。

### Q4 ROI 日志门

- 基线 argv = `run_baseline` 体例，既有 `--core` 段内加 `-d pipe`（`--threads 1` 后；门断言解析出行数 ≥1 即证 `-d` 被接受，不另干跑）；
  新跑器 `run_baseline_capture` 回 `(stdout, stderr)`（现 `run_baseline→String` 各门自有，不破签名）；
  解析 **stdout** 的 `modified/identical roi IN` 行（`dt_print_ext` 走 `printf`，`darktable.c:2950-2958`；`stderr` 只留 `can't open XMP` 守卫）：
  行首跳 `%11.4f ` 时间戳后，格式 `%-25s %-3s %-16s %-22s %4s roi roo masking vbuf`（`:209-210`），
  roi=该模块 wanted output，roo=`--> …`=needed input（调用点 `:2581` 把 `roi_out` 填 `roi_in` 形参）；identical 行无 roo → input≡output。
  tiling 守卫：断言 pname 不含大写 `T`（`pname[1]!='T'`，`:192`；小写 t 在 export 恒在；内存预检 61 MP 下恒不 tiling；有则红）；闭世界：解析出的 op 集 ≡ 本变体预期集（多一行即红）。
- 打行条件 = 自定义 `modify_roi_in`（`imageop.c:4719-4722`）+ enabled（`_skip` 跳过即无行，`:2300-2306`）。邻接前提：16.5..24.0 中间件默认全关（闭世界红兜底）。
  基线集恒有 `{rawprepare,highlights,demosaic,finalscale}`；
  flip 行仅 flip 变体（crop-only 变体 flip 缺条目→autodetect→NONE→disabled，`flip.c:418-424`，故无行）；crop 行仅 crop 变体（`crop.c:899-903` 默认禁用，
  且样张无 camera_ratio/usercrop 自启用——flip-only 变体无 crop 行自证，`crop.c:904-960` 已排除）；lens 行仅 lens 变体（只断言出现，值不对照）。
  上游独有：rawprepare modified（DNG 边距 5920×3950→5760×3840）、finalscale identical；
  预期静默表：`{temperature,colorin,colorout,gamma,exposure}` + 按变体缺席的 flip/crop/lens（缺席须在表内，否则红）。
- 对照（严格绝对相等，无回落分支，取 `forward` 侧，按变体裁剪）：五字段 `(x,y,w,h,scale)` 逐字段相等（上游 `dt_iop_roi_t` 五字段，`pixelpipe.h:34-38`；
  identical = 整结构 memcmp，`:172`；`sc=%.4f` 回比 1.0，`:179/:186`）。对照域：flip1→`{flip}`、flip5→`{flip}`、crop→`{crop}`、flip5+crop→`{flip,crop}`、+lens→`{flip,crop}` + lens 仅出现断言；
  先决按变体锚定（有 flip 行用 flip、无 flip 行用 crop 行：我方 forward 该节点输出五字段 == 上游该行 roi 五字段；锚失配即红，报告诊断，不降级）；
  继而对照域内各节点 `{input,output}` 逐字段相等；终帧三方比 `(w,h)` + scale 1.0 = helper 终帧（原点）== 我方 PNG == 基线 PNG
  （raw dims 末条 x/y 非零仅 bookkeeping，不参比；上游侧即 `dt_image_get_final_size` 经 dummy 管线 `get_dimensions`，`image.c:1291-1344`）。

### Q5 裁剪比例演示

- 新子命令 `crop-demo --input <DNG> --out <DIR>`（样张 pin `5G4A9394-compressed-lossless.DNG`，`with_gamma=false` 与 Q3 对齐）：经 `develop-probe` 链 + crop 节点出 16-bit PNG，打印 `crop-demo: variant NAME WxH`。
  四变体（5760×3840，二进制精确分式；V1-V3 ratio `-1/-1` 默认无修剪，V4 `ratio_n=5,ratio_d=7`）：
  V1 自由 `(0.25,0.25,0.75,0.75)`→`(1440,960,2880,1920)`；V2 16:9 `(0,0.078125,1,0.921875)`→`(0,300,5760,3240)`；
  V3 3:1 `(0,0.25,1,0.75)`→`(0,960,5760,1920)`；V4 aligner `(0.125,0.125,0.875,0.875)`→`(720,480,4319,2880)`
  （`align_w=rd=7`，dw=4320%7=1，x+=0，w-=1）。
- 诚实注记：无 `_commit_box`（B91 不转写 GUI），ratio 只喂 aligner（Q5b）；“比例臂”= 对齐修剪演示。
- `Scripts/rust-b9-crop-demo.sh`：release 构建跑两遍；断言四变体尺寸 = 手算值；V1 与基线同参数尺寸相同由 Q3 自由裁剪门证明
  （同盒同参，链路相接，脚本不断言基线）；两遍逐字节等。

### Q5b 公式注记

`px=W*cx, py=H*cy, odx=W*(cw-cx), ody=H*(ch-cy)`（`crop.c:520-577`；`cw/ch` 为右/下沿非宽高）；`x=0.max(px as i32)`（`as` 向零截断）、
`w=4.max(odx as i32)`（`MAX(4,·)` 地板）；导出 + `rd!=0&&rn!=0` 时 aligner 修剪：`w>=h? align_w=rd,align_h=rn : 反之`，
  `_reduce_aligners`（`:304-321`，7→2 试除）→ exact 才 `dw=w%align_w, dh=h%align_h, x+=dw/2, w-=dw`（同 h）；默认 `-1/-1` 化约至 1,1 → exact=false → 永不修剪。

### Q6 搬家

- `dims_oracle.rs`、`flip_crop_chain.rs` 移 `apps/lightamer-cli/tests/`，`geom_id_at`/`display_id_at` 删除，id 改字面量
  （`flip`/`crop`/`finalscale` = 69.4 已验；cli tests 不在门内，`lens_gate.rs` 先例）。
- `lightamer-cli/Cargo.toml` 加 `lightamer-oracle` dev-dependency（`path`，工作区内）；`Cargo.lock` 只此一变，提交前 `git diff` 核。
- 搬后 `grep -rn "geom_id_at|display_id_at" crates/lightamer-pipeline/tests/` 为空；`finalscale_render.rs` 的自有 `find` 闭包保留（非搬家对象）。

## 2 评审意见 → 处置

一审 `waves/B92-design-review.log` 首行：`NO-GO / 16 issue`（M1–M4 + m1–m12）。逐条实读核对后处置如下，设计节已按处置改完（一审修订版）。

| # | 评审意见 | 核对与处置 |
|---|---|---|
| M1 | flip SWAP 也拒绝，设计称全放行 | 实读确认（`stream.rs:1419-1424` frame=final_out 输出空间；转置跨空间 + 全帧 contains 失配）：放行收窄非 SWAP；测试改假 mirror/swap/shrink 三件 + `geom_stream.rs` 真模块归因（SWAP→`flip`、crop→`crop`、非 SWAP 放行） |
| M2 | Q4 锚失配 + 无预期行集 | 确认：打行条件 `imageop.c:4719-4722`；期望行集/上游独有（rawprepare 边距 5920×3950→5760×3840，`decode --dump` 实测）/静默表三列；先决 + 关系回落（无跳过） |
| M3 | Q5 公式错（漏 `-cx` 项/地板/原点）+ 定比不可实现 | 确认（`compute_roi_out:199-235`）：公式重写；四变体给显式精确盒 + V4 aligner 手算 `(720,480,4319,2880)`；ratio 诚实注记（只喂 aligner） |
| M4 | `finalscale_render.rs` 的 MODULES 使空证伪 | 确认（`:15-35` 自有 `find` 闭包）：门 pattern 收窄 `geom_id_at\|display_id_at`，该文件保留 |
| m1 | `final_roi_for` 去留 + kind 映射未引 | 收：保留作 base 构造器；kind 经 `pipe_kind()`（`engine/render.rs:115-123`） |
| m2 | 错串前缀 + “无分配”措辞 | 收：注 `render chain: ` 前缀（`pipeline/render.rs:237`）；改“无像素分配” |
| m3 | 路由仍按输入尺寸 | 收：声明不变 + crop 大入小出后果（缺口） |
| m4 | admit 摘要漏臂 | 收：补四臂 |
| m5 | crop 拒绝机制补 rout 臂 | 收：不断言哪一臂 |
| m6 | StreamFallback 加字段冗余 | 收：零结构体改动（臂内可达） |
| m7 | 盒值/内型/签名未定 | 收：盒 `(0.25,0.25,0.75,0.75)` -1/-1；`flip: Option<u32>`/`crop: Option<CropBox>`；`chain` 加两参 + `lens_demo:190` 纹波 |
| m8 | `main.rs` 接线双漏 | 收：`check_only` + dispatch + `crop-demo` 子命令 |
| m9 | 四门参数化 + prefs 纪律 | 收：期望尺寸按变体参数化；每测试函数一对 prefs |
| m10 | identical 规则 + `-d` argv + 尺寸行引用 | 收：无 roo→恒等；argv `--core -d pipe` 实现时验；引用 `get_dimensions` |
| m11 | 22 MP 样张未点名 | 收：`5G4A9394-compressed-lossless.DNG` |
| m12 | 引用行号 4 处 | 收：`:129-210`/`:2581`/DESC `flip:61-67`/`crop:79-85`/v3 `:43` |

二审 `B92-design-review.log`（`--- second round ---`）：`NO-GO / 13 issue`（R1–R13；一审 11 全落地、5 部分见下）。

| # | 评审意见 | 核对与处置 |
|---|---|---|
| R1 | V4 ratio 7/5 未定 n/d | 收：显式 `ratio_n=5,ratio_d=7`（`align_w=rd=7`，dw=1） |
| R2 | ratio 口径矛盾（0/0 vs -1/-1） | 收：统一 `-1/-1`（V1-V3 与 Q3 自由盒同；0/0 与 -1/-1 尺寸同路径异，弃 0/0） |
| R3 | lens 无 modify_roi_in，期望集错 | **驳回**：评审 grep 了不存在的 `lens.c`；真身 `lens.cc:3581` 有定义（B9-0 E9 同证），`+lens` 保留；lens 行只断言出现 |
| R4 | Q4 先决弱 + 回落是降级放行 | 收：删回落分支；先决升全字段；红即红、报告诊断根因 |
| R5 | `CropBox`/`CropParams` 撞名 | 收：探针复用 `xmp::CropParams`，无新类型 |
| R6 | 纹波漏门测 + HELP | 收：设计列全 7 构造 + 6 调用 + HELP |
| R7 | crop-demo 无入口 | 收：补 match 臂 + HELP + check_only |
| R8 | argv 重复 `--core` | 收：既有 `--core` 段内加 `-d pipe`；门行数断言即证 |
| R9 | 处置称引用而设计无文 | 收：设计补 `image.c:1291-1344` 终帧三方相等 |
| R10 | 恒等盒亦拒漏述 | 收：改“crop 一律拒绝” |
| R11 | 不动点须偶帧前提 | 收：补 `(W-s)` 偶前提 |
| R12 | Q5 基线链路缺 | 收：V1 基线相等由 Q3 自由裁剪门证明（同盒同参），脚本不断言基线 |
| R13 | `lens_demo`/`ca_demo` 漏 | 收：lens 传 None 保留自建终帧；ca 显式排除 |

三审 `B92-design-review.log`（`--- third round ---`）：`NO-GO / 5 issue`（S1–S5；R1–R13 确认全落地，R3 驳回成立）。

| # | 评审意见 | 核对与处置 |
|---|---|---|
| S1 | 期望行集缺 per-variant enabled 语义 | 收：flip/crop/lens 行按变体；基线集恒四；静默表含按变体缺席者（`_skip :2300-2306`、`flip.c:418-424`、`crop.c:899-903`） |
| S2 | 基线 XMP 接线缺 + None/autodetect 未对齐 | 收：门内 `write_flip_crop_xmp`；前提样张 EXIF==1，门内断言 |
| S3 | 先决/对照漏 scale | 收：五字段（`pixelpipe.h:34-38`） + `sc=%.4f` 回比 1.0（memcmp `:172`、`sc` `:179/:186`） |
| S4 | 偶前提须分轴 | 收：FLIP_X/180 看 W、FLIP_Y/180 看 H、NONE 免；假 mirror 定 orientation=2 |
| S5 | 探针复用纹波（转换/encode/None/双形）+ R6 措辞 | 收：单 cell/六 cells 转换、Crop 三件、None=不插节点、双形全路径 + 同步纪律；“4 单测 + 1 产线” |

四审 `B92-design-review.log`（`--- fourth round ---`）：`NO-GO / 9 issue`（T1–T9；S1–S5 确认全落地）。

| # | 评审意见 | 核对与处置 |
|---|---|---|
| T1 | +lens 变体基线 XMP 缺 lens 条目 | 收：加第三条目 `LensParams::auto_lensfun()`（lens 缺省禁用，`imageop.c:245`） |
| T2 | 探针/demo helper kind 未定 | 收：明示 `PipeKind::Export`（V4 修剪所系） |
| T3 | tiling 多行未处理 | 收：pname 无 `T` 断言（有则红） |
| T4 | 非预期行无闭世界断言 | 收：op 集 ≡ 预期集 |
| T5 | crop 自启用未排除 | 收：flip-only 变体无 crop 行自证（`crop.c:904-960` 已排除） |
| T6 | 引用行号漂移 | 收：`:172`、`:179/:186`、`pixelpipe.h:34-38`（设计 + S3 处置行同改） |
| T7 | 奇帧拒测缺 + 真 orientation 未钉 | 收：假加 65×48+o2 拒 / 64×49 放（X-mirror 单轴，奇数落不读轴；Y 轴由真 o1 覆）；真钉 1 与 2 |
| T8 | with_gamma 与 CLI 校验未定 | 收：门 `with_gamma=false`；N∈0..=7（0 恒等直通，门不用）；盒缺省 -1/-1；非法 typed 拒绝 |
| T9 | 终帧/先决口径未收窄 | 收：三方比 `(w,h)` + scale；先决/对照取 forward 侧 |

五审 `B92-design-review.log`（`--- fifth round ---`）：`NO-GO / 6 issue`（U1–U6；T1–T9 确认全落地）。

| # | 评审意见 | 核对与处置 |
|---|---|---|
| U1 | Q4 先决/对照缺 per-variant 语义 | 收：对照域按变体裁剪（单/双节点）；先决有 flip 用 flip、无用 crop |
| U2 | V3 标签 2:1 错（实 3:1） | 收：改标 3:1（盒与尺寸自洽） |
| U3 | Q2 全称量词过强（方帧/小帧反例） | 收：SWAP 加 `W≠H` 前提、crop 加帧 >32 前提 |
| U4 | Q1 方向门缺 EXIF 断言 | 收：补门内断言 EXIF==8 |
| U5 | tiling 谓词大小写 + 预检未点名 | 收：`pname[1]!='T'` + 点名内存预检 |
| U6 | 标题旧 + lens premise 缺 + 61MP 缺 flip 1 注记 | 收：标题五审修订版；补 lens 缺省禁用句；补 61MP 注记 |

六审 `B92-design-review.log`（`--- sixth round ---`）：`NO-GO / 9 issue`（V1–V9；U1–U6 确认全落地）。

| # | 评审意见 | 核对与处置 |
|---|---|---|
| V1 | roi 日志走 stdout 非 stderr | 收（实读 `darktable.c:2950-2958` 确认）：新跑器回 `(stdout, stderr)`，解析 stdout，XMP 守卫留 stderr |
| V2 | 小帧括号阈值错 | 收：删错误括号，留“帧 >32 前提”单句 |
| V3 | 16.5..24.0 中间件前提未述 | 收：补邻接前提句（闭世界红兜底） |
| V4 | 时间戳前缀未述 | 收：补跳 `%11.4f ` 注记（`darktable.c:2950-2958` 实证） |
| V5 | helper 文件/引用形欠定 | 收：点名 `chain.rs` + `lookup: &L` + `base: &GeomRoi` |
| V6 | demo with_gamma + 脚本样张未定 | 收：`with_gamma=false`；脚本 pin 5G4A9394 DNG |
| V7 | Q1 `--flip` 载体含糊 | 收：改“Q3 门 flip 1/5 承担” |
| V8 | 实读头引用缺 8 处 | 收：补齐 |
| V9 | “不断言”自缠 + 缺变体对照表 | 收：测试只断言 id + `GeometryChange`；补五变体对照域表 |

七审 `B92-design-review.log`（`--- seventh round ---`）：`NO-GO / 3 issue`（W1–W3；V1–V9 确认全落地）。

| # | 评审意见 | 核对与处置 |
|---|---|---|
| W1 | helper 末条带偏移，直用双加 | 收：helper 落原点 `(0,0,w,h,scale)`（B9-1 门注释同断） |
| W2 | 组合变体 flip 值未 pin | 收：pin 5 + 五变体期望尺寸表 |
| W3 | 方向门缺期望终帧 | 收：补 `6376×9568` |

八审 `B92-design-review.log`（`--- eighth round ---`）：`GO / 4 issue`（W3 未落地 + X1–X3；全 minor）。

| # | 评审意见 | 核对与处置 |
|---|---|---|
| W3 | 期望终帧未落地（虚假处置） | 收：`:29` 补 `6376×9568` + 实读头加样张引用（确为上轮漏改） |
| X1 | 三方口径与落原点矛盾 | 收：pin 比较物为 helper 终帧（原点）；raw dims 偏移仅 bookkeeping |
| X2 | 空链臂 base 非原点风险 | 收：空链同样落原点 + 生产 base 恒原点前提 |
| X3 | 61MP 样张未 pin | 收：pin `7RM5-LosslessCompressedLarge.ARW`（EXIF 1）+ ColorChecker 冲突注记 |

## 3 引擎改动

| 文件 | 改动 |
|---|---|
| `pipeline/src/chain.rs` | +`final_frame_for`（scratch commit→`dimensions`→末条落原点；空链落原点）+ 单测 `final_frame_reorigins_to_render_coordinates` |
| `pipeline/src/lib.rs` | 导出 `final_frame_for` |
| `pipeline/src/fakes.rs` | +`FakeMirror`（X 镜像，`roi_out` 回显/`roi_in` 读 `ctx.buf_out` 反射） |
| `pipeline/src/stream.rs` | +`mirror_admits_on_even_frames`（96×64 放 + 64×49 放，证分轴）+`mirror_refuses_on_odd_widths`（65×48 拒） |
| `engine/src/render.rs` | `ModuleSourceAdapter` 提前构造复用；两调用点改走 helper（base 经 `final_roi_for`，kind 经 `pipe_kind()`）；`:1337` 臂对 `StreamRefused` 包装帧 WxH/字节 + 整帧上限（零结构体改动）；+`TestCrop`（左半）+`final_frame_uses_the_dimensions_row`（128×256 + 首像素）+`stream_refusal_names_frame_and_limit`（`mod_crop` + 128x256/524288/458752） |

## 4 XMP 与工具改动

| 文件 | 改动 |
|---|---|
| `cli/src/xmp.rs` | +`FlipParams::from_bits` +`CropParams`（v3/24B LE）+ 两单测（`from_bits(5)`→`05 00 00 00`；盒逐段 LE） |
| `cli/src/develop_probe.rs` | `ProbeRequest` +`flip: Option<u32>`/`crop: Option<CropParams>`；`chain()` +2 参（lens 后插 flip→crop）+`flip_params`/`crop_params` 转换；`run()` 终帧走 helper（Export）；chain 表单测 +flip/crop 行 |
| `cli/src/crop_demo.rs`（新） | 四固定变体经探针链出 16-bit PNG + `crop-demo: variant NAME WxH` |
| `cli/src/main.rs` | `--flip N`（0..=7）/`--crop X,Y,W,H[,N,D]`（缺省 -1/-1）解析 + `crop-demo` 子命令 + HELP 两行 |
| `cli/src/lib.rs` | +`pub mod crop_demo` |
| `cli/src/lens_demo.rs` | `chain()` 补 `None, None` |
| `cli/tests/develop_gate.rs` / `lens_gate.rs` | `ProbeRequest` 补 `flip/crop: None`（各 3 处） |
| `cli/README.md` | +crop-demo/探针选项三行 |
| `cli/Cargo.toml` + `Cargo.lock` | +`lightamer-oracle` dev-dep；lock 恰 +1 行 |
| `cli/tests/{dims_oracle,flip_crop_chain}.rs` | 搬家 + id 字面量（`flip`/`crop`/`finalscale`），helper 删除 |
| `cli/tests/geom_stream.rs`（新） | 真模块归因 4 法（SWAP 拒→`flip`、o1/o2 放、crop 拒→`crop`、SWAP+crop 归因 `flip`） |
| `Scripts/rust-b9-crop-demo.sh`（新） | release 双跑 + 四尺寸断言（od 读 IHDR，不解码）+ 逐字节 + evidence |

## 5 门用例表

22MP（`5G4A9394-compressed-lossless.DNG`，release，`--test-threads=1`；起跑 free=65%/swap=9.2GB，22MP 级放行）：

| 变体 | 期望尺寸 | 我方 | 基线 | 四门 | 读数 |
|---|---|---|---|---|---|
| flip 1 | 5760×3840 | ✓ | ✓ | ✓ | 通道差 ~1e-8 |
| flip 5 | 3840×5760 | ✓ | ✓ | ✓ | 通道差 ~1e-8 |
| crop | 2880×1920 | ✓ | ✓ | ✓ | 通道差 ~1e-8 |
| flip5+crop | 1920×2880 | ✓ | ✓ | ✓ | 通道差 ~1e-8 |
| flip5+crop+lens | 1920×2880 | ✓ | ✓ | ✓ | 通道差 ~1e-8；notices 空；双跑逐字节等 |
| 全函数 | — | — | — | prefs 前后逐字节等 | 两遍绿（60.65s / 39.08s） |

61MP（`7RM5-LosslessCompressedLarge.ARW` 四变体）+ ColorChecker 方向门：swap 8.97–9.2GB ≥ 8.5GB，判停未跑（§8 读数），实现已就位（`flip_crop_61mp_matches_baseline` + `flip_direction_renders_transposed`）。

## 6 ROI 日志门的对照表

基线 `-d pipe` stdout（22MP，5 几何变体全跑，36.84s 绿）：闭世界 op 集≡预期、tiling 守卫过、flip/crop `{input,output}` 五字段逐字段等、先决锚定过、终帧三方 `(w,h)` 等。

| 变体 | 上游行集 | 对照域 | 结果 |
|---|---|---|---|
| flip1 | 恒四 + flip | `{flip}`（先决 flip） | 绿 |
| flip5 | 恒四 + flip | `{flip}`（先决 flip） | 绿 |
| crop | 恒四 + crop | `{crop}`（先决 crop） | 绿 |
| flip5+crop | 恒四 + flip + crop | `{flip,crop}`（先决 flip） | 绿 |
| flip5+crop+lens | 恒四 + flip + crop + lens | `{flip,crop}` + lens 仅出现 | 绿 |

恒四 = `{rawprepare,highlights,demosaic,finalscale}`；静默 = `{temperature,colorin,colorout,gamma,exposure}` + 按变体缺席者。解析器单测 2 法（合成行 + tiling/空拒绝）常跑绿。

## 7 演示的出图尺寸表

| 变体 | 盒 | 期望 | 实测 | 基线 |
|---|---|---|---|---|
| V1 free | (0.25,0.25,0.75,0.75) -1/-1 | (1440,960,2880,1920) | 2880×1920 ✓ | = Q3 自由裁剪门（同盒同参） |
| V2 16:9 | (0,0.078125,1,0.921875) -1/-1 | (0,300,5760,3240) | 5760×3240 ✓ | — |
| V3 3:1 | (0,0.25,1,0.75) -1/-1 | (0,960,5760,1920) | 5760×1920 ✓ | — |
| V4 aligner | (0.125,0.125,0.875,0.875) n=5,d=7 | (720,480,4319,2880) | 4319×2880 ✓ | — |

脚本两遍 ALL GREEN（48.08s / 47.18s），两遍逐字节等，evidence 217M 四 PNG。

## 8 全套校验命令与结果

| 命令 | 结果 |
|---|---|
| `Scripts/machine-guard.sh` | GUARD PASS（历次 heavy=0；free 54%→65%） |
| `cargo build --workspace --all-targets --locked` | 0 警告 0 错误（3m11s；中途修 fmt 一轮、clippy 5 处：literal 下划线/assert!(false)/panic→Result/type 别名+函数拆分） |
| `Scripts/rust-test.sh` | fmt OK + clippy-clean + **1317/0/29**（基线 1304/0/25；+13=chain1+stream2+engine2+xmp2+geom4+parser2，+4 ignored=门；13m02s） |
| `cargo doc`（`-D warnings`） | 零警告 |
| `cargo xtask layers` | 31 crates OK |
| `check-order-sync` | 97 modules OK |
| `cargo xtask check-no-iop-names` | 4 roots clean |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `extract.sh {flip,cropgeom,dims} --check` + `--pincheck` | OK + PINCHECK OK（对照架零触碰） |
| 22MP 门 ×2 | 两遍绿（60.65s / 39.08s；通道差 ~1e-8；lens notices 空；双跑逐字节） |
| ROI 门 ×1 | 绿（36.84s；五变体全对照） |
| `Scripts/rust-b9-crop-demo.sh` ×2 | ALL GREEN（48.08s / 47.18s） |
| 搬家门 ×2 模式 | 并行 2/1 绿 + `--test-threads=1` 2/1 绿 |
| 61MP（A7R5 变体/方向/`lens_gate`/`develop_gate`/b8 脚本） | 未跑：swap used 8.97–9.2GB ≥ 8.5GB（free 62–65% 过，swap 卡线；§10 挂账） |

## 9 偏差

| # | 任务书预判 | 实读/实测 | 影响 |
|---|---|---|---|
| D1 | §1.2 流式入口对 flip 放行/拒绝待核 | 非 SWAP 放行、SWAP 拒绝（探针在输出空间）；crop 一律拒绝 | 设计 Q2 收窄 + geom_stream 钉死 |
| D2 | Q4 解析 stderr | 日志走 stdout（`dt_print_ext` = `printf`） | 新跑器回 `(stdout, stderr)` |
| D3 | Q4 每模块单行假设 | tiling 下每 tile 每模块一行 | pname 无 `T` 断言 |
| D4 | Q5 定比臂 | ratio 只喂 aligner（无 `_commit_box`） | 演示改显式盒 + aligner 变体 |
| D5 | Q5b 公式 `w=(cw*W)` | `odx=W*(cw-cx)`（cw 为右沿）+ `MAX(4,·)` + 原点 | 公式重写，四变体手算 |
| D6 | 引擎二次提交代价 | commit 无像素分配（lens 小量表查） | 可接受，直述 |
| D7 | 终帧 = dims 末条直用 | 末条带输入相对偏移，须落原点 | helper 落原点（B9-1 门注释同断） |
| D8 | 门 XMP 只 Flip/Crop 条目 | +lens 变体须第三条目（lens 缺省禁用） | `write_variant_xmp` 加条目 |
| D9 | 22MP 门不设 lensfun pin | 我方 lens 旁路致 868 LSB 分叉 | 门内 `pin_lensfun_db` + notices 断言（lens_gate 体例） |
| D10 | 脚本 `od -tu4` 读 IHDR | od 按 native LE 读，BE 尺寸错 | 改 `-tu1` 逐字节组装 |

## 10 挂账

1. **61MP 四门未跑**（A7R5 四变体 + ColorChecker 方向 + `lens_gate`(GFX100S) + `develop_gate` + `rust-b8-lens-demo.sh`）：swap 线卡死（8.97–9.2GB），实现就位，归塔台择机跑。
2. **几何腿流式渲染**：SWAP flip / crop 链超限即 `StreamRefused` 失败；100MP 级几何链无路（A7R5 走整帧不受影响）。
3. **B9-1 挂账延续**：流式收缩腿（本批拒绝说明已落，渲染仍缺）、NULL+image process 测隙、预裁剪缺口 B（highlights/cacorrect/lens 封存尺寸）、`clip&zoom` 缺口。

## 11 风险

- 61MP 门零实测：22MP + ROI 门只证 22MP；61MP 几何（尤其 ColorChecker 转置出图）待跑。
- 基线 `-d pipe` stdout 体积：61MP 下若 tiling，ROI 门按设计红（预期不 tiling，未实测）。
- `probe_mirror_nodes` 与 `develop_probe::chain` 手工镜像：改一处须改另一处（注释 + 本报告 pin 死，无编译期约束）。
- `xmp::CropParams` 与 `oracle::CropParams` 同形双存：源皆 `crop.c:60-68`，改一处必对另一处（本报告 pin 死）。

## 12 自审处置

`B92-review.log` 首行：`PASS / 0 error + 4 minor`（静态审查，未跑测试；日志原文不改）。

| # | 自审意见 | 处置 |
|---|---|---|
| 1 | 拒绝上下文动词失实（输出帧未必越限） | 收：改文案 `wanted frame …; the input frame topped …` + 注释注记收缩链前提；§1 同改 |
| 2 | `--crop` 标签 `X,Y,W,H` 与分式边语义矛盾 | 收：HELP + 三用法串 + README 改 `CX,CY,CW,CH`（ca-demo 真像素盒不动） |
| 3 | §2 T7 与实现漂移（假 o1→64×49） | 收：§2 行 + §1 测试句同改（X-mirror 单轴，Y 由真 o1 覆） |
| 4 | 报告状态头陈旧 | 收：改「收口」 |

复验：`cargo test -p lightamer-engine --lib render::tests::stream_refusal_names` 绿（子串不断言动词）；`cargo fmt --check` + `cargo clippy -p lightamer-cli -p lightamer-engine --all-targets -- -D warnings` 绿。

## 13 验收清单

- [x] 引擎取终帧（Q1）+ 流式拒绝说明与测试（Q2）
- [x] XMP + `develop-probe` 选项（Q3）
- [x] 22MP 五变体门 + ROI 日志门（Q3/Q4）；A7R5/方向门实现就位、内存线未跑
- [x] 裁剪演示子命令 + 脚本双绿（Q5）
- [x] 搬家（Q6）+ 文档纯追加
- [x] 设计评审 GO（八轮：NO-GO/16→/13→/5→/9→/6→/9→/3→GO/4，全处置）
- [x] 全套校验逐项有真实命令与结果（§8；61MP 按内存线如实记未跑）
- [x] 自审结论与处置闭环（§12）
- [ ] 临时清理 + 提交（`refs #32`，不 push）
