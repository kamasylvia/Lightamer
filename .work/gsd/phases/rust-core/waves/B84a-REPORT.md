# B8-4a lens 模块转写批报告（Lensfun 路径 + 手动暗角 + 派发）

> 状态：设计评审前。基线 HEAD `a04012c1`；`rust-test.sh` 基线 passed **1218** / failed **0** / ignored **23**。

## 0 结论头

`lens` 转写落地：座位补齐（拷贝/TCA/`sflags`/owned 桥/`Sync`/暗角取样 + 3 守卫）+ `lightamer-raster`
`compute_sample` + 模块五文件 + 17 产品门 + CLI 链接门 + X-T5 计时探针。设计三轮收敛
（ROUND1 NO-GO/5E+17M → ROUND2 NO-GO/3E+6M → ROUND3 GO/0）。门全绿：默认值五机身/单色/R1/
sanitize 九串逐位；commit 全探针逐位（含 unset 反馈腿/内嵌回落/越界 99/部分失配）；B83 §6 像素全表逐位
（三校正各开各关/inverse/scale/几何目标/TCA 覆盖/鱼眼 step-1/一体机/仅暗角四档/Lensfun+暗角/99）；
失配与无库恒等及 notice；ROI/tiling 全幅 + 双子框；确定性双跑；顺序邻接。自审 FAIL/3E+7M 当批全处置
（E1 解嵌套 + 部分失配门；E2 先截断 + 分数子框门；E3 暗角腿恒无 bypass + 门；M1 Maker 守卫；M3 全
`to_bits`；M4 owned 私有；M5 拷贝失败透传；M2/M6/M7 保留注记）。舍：Q7 `distort_*` 归 B8-4b。

## 1 设计（先行，Q1–Q8；ROUND1 修订版）

实读：`lens.cc` @ `0217b5f1d5` 经对照架 24 `.inc`（`crates/lightamer-oracle/upstream/lens_*.inc`）+ `lensfun.h.in`
（`external/lensfun/include/lensfun/`）+ 座位/管线/先例源码。行号以 `.inc` 文件名为准。

### Q1 转写范围与切片

- 座位（`lightamer-lensfun`，只增）：`ffi` 加 `lf_lens_new/destroy/copy`（`lensfun.h.in:1196-1218`）、
  `lf_lens_add/remove_calib_tca`（`:1275-1280`）、`lfLensCalibTCA` 镜像（`Model: c_int`/`Focal: f32`/
  `Terms: [f32; 6]`，`:572-580`；add 腿构造写入，`Terms[2..6]` 显式置零）+ `LF_TCA_MODEL_*` 三常量；
  `db.rs` 加 `OwnedLens`（`copy_of/clear_tca/add_linear_tca`，RAII，`Drop→lf_lens_destroy`）+
  `find_cameras_ext/find_lenses_ext`（显式 `sflags`；旧 `find_*` 委托 `LOOSE` 零行为变；lens 路三处全传 `0`）+
  `Modifier::new_for_owned/initialize_for_owned(&OwnedLens)` 桥 + `unsafe impl Sync for Modifier`
  （契约：并发仅四 const 腿 `ApplyColorModification/ApplyGeometryDistortion/ApplySubpixelDistortion/
  ApplySubpixelGeometryDistortion`，产品并发仅首尾两腿，另两零调用同覆盖；`GetAutoScale` 非 const 永不并发，
  探针单线程；上游以 OpenMP 共享同一 modifier 跑行循环，`process.inc`/`modroi.inc` 为证）。
  不加 `interpolate_*`（零调用）与暗角取样（= `ApplyColorModification` 已有，`grid.inc:26`）。
- `lightamer-raster` 加 `compute_sample(kind, buf, w, h, lane, x, y)`（`interpolation.c:502-574` 转写，复用同文件
  `upsampling_kernel/mirror/maketaps`；`compute_pixel4c` 系同坐标四通道，不适用 TCA 分通道采样）+ `half_width` 提
  `pub`（modroi 需 bicubic 宽 2）。`mixf` 转写以对照架 `mixf.inc` 为准（`a==0/1` 早退 + `fmaf`，早退可观测不得化简）。
- 模块 `modules/lens/`：`mod.rs`（DESC 沿 stub 13.0/14 + 28.0/15；`flags=TILING|TILING_FULL_ROI|DISTORT`
  （`flags()` + `operation_tags()=IOP_TAG_DISTORT`，`lens.cc:311-320 @0217b5f1d5`；另两位置无词表）；`group=Correction`；
  `FIELDS` 25 键；`create()` + `with_db(Arc<LensfunDb>) -> SharedModule` 注入构造）+ `params.rs`（读取/回落/
  sanitize/默认值）+ `grid.rs`（`grid.inc` 七函数）+ `vignette.rs`（`vignette.inc` 三函数）+ `db.rs`（句柄解析）。
- piece（`LensCommit`，**pub**，门经下探读探针）：`method/modify_flags/owned: Option<OwnedLens>/inverse/scale/
  crop/focal/aperture/distance/target_geom: Geometry/do_nan/tca_override/monochrome/v[3]/full_w/full_h/
  mods_done/autoscale/cam_found/lens_found/bypass: Option<BypassReason>`。RAII 映射（`pipe.inc:1-6/8-23`）：
  `init_pipe/calloc`↔构造，`cleanup_pipe`↔`OwnedLens::Drop` + 自动释。B8-4b `distort_*` 读同一结构，零预留字段。
- 不转写：内嵌 11 段（`_get_method` 回落 LENSFUN）、`_distort_mask_lf` 本体、OpenCL、GUI（含预览块死臂）、
  `legacy_params`（B12）、`mask_display` alpha 臂（对照架胶水 `memset 0` 证死）。

### Q2 库句柄与生命周期

- `LensModule { source: DbSource }`，`DbSource::{Injected(Arc<LensfunDb>), Default}`；`Default` 走进程内
  `static OnceLock<Option<Arc<LensfunDb>>>`，单点 `default_db()` 读 `LIGHTAMER_LENSFUN_DB` 一次并 `load_dir`，
  缺失/失败→`None`→旁路件 + notice。`Send+Sync` 由座位互斥 + `Arc`/`OnceLock` 传递。
- `find_*` 并发由座位内互斥串行；`Modifier` 每次 `process/modroi/distort` 现建现毁（与 `_get_modifier`/`delete`
  同生命周期）；`&Modifier` 跨行共享（step-1 行内求值，`buffer=FALSE` 逐字；Q1 的 `Sync` 契约为据）。
  网格求值缓冲 16 字节对齐（座位 `check_aligned` 门）。
- `OwnedLens: Send+Sync` 契约：发布前 `&mut` 独占构造（拷贝 + TCA 改写），发布后经 `*const` 只读
  （桥函数取 `&OwnedLens` 传裸指针给 `Initialize`/`new` 的 `*const lfLens` 形参；发布后仅 `&OwnedLens` 流入
  桥与探针，全仓无 `&mut` 再借用），写进 `unsafe impl`。
  名截断：文本格先 NUL 截断再字节截 127（`strlcpy.inc` 字节语义）。
- 结构保证：座位无 `Load()` 形 API；审计沿用 B83 式 `grep -rn "\.Load(\|LoadDirectory"`。

### Q3 默认值

- `resolve_defaults(image, db) -> D10{ lens/camera/crop/aperture/focal/scale/modify_flags/distance/
  target_geom/method }`（`image_defaults` 与 `commit` unset 腿共用）：sanitize 逐字；双空守卫
  `maker[0]||model[0]`（`model[100]` 首字节恒等于原串首字节，截断可省已证）；`FindCamerasExt(maker, model, 0)`
  （全值双参）→ `FindLenses(cam0, NULL, lens, 0)`；一体机两腿（A：首查 miss + `Mount[0]` 小写→清空重查；
  B：查中 + 名空（原始空或 A 腿清空后）+ 小写→首个最短 `Model` 写回，`<` 留首个；原始空名 + 首查即中跳过
  A 直入 B）；两层命中：cam 中→`crop=cam0.CropFactor` + `scale=autoscale`，lens 中→`target_geom=
  from_lensfun(lens.Type)`（`defaults.inc:100`，鱼眼头得 2）；cam 中 + lens miss → geom 留 RECTILINEAR 初值。
  `aperture/focal` 恒 EXIF 直写；单色→`DIST_VIGN`（`image.c:185` = `raw.monochrome||monochrome_bayer`）；
  `distance: 0→1000`；
  `method=LENSFUN`。`enabled=false`（`src/develop/imageop.c:404` 全关，lens 无覆盖）。
- autoscale 哑件列参：`scale=1.0`/`mask=ALL`/`force=FALSE`/`inverse` 透传给 `GetAutoScale`、空镜头名→1.0
  （`autoscale.inc:8/20-38`），`orig=image.width/height`。
- orig 口径：两边同为裁剪后尺寸（上游 `p_width/p_height` 即裁剪后，任务书 §1.13；`image.width/height` 同值），
  无偏差；`RawFacts.p_width/p_height` 注释修复由本批接下（任务书 §3.3）。
- 无库：EXIF 直写 + `method=LENSFUN`（上游留 calloc 0 再经 `_get_method` 回落到同一值，归一化）。

### Q4 commit

- 25 键读取：`method/modify_flags/inverse/target_geom/md_version` 走 `int` 格，`camera/lens` 走 `text` 格，
  `tca_override/has_been_set` 走 `bool` 格，余 16 走 `float` 格；缺键回落 = `$DEFAULT` 有则彼值（method 1/
  flags 7/inverse 0/scale 1/geom 1/tca_sw F/tca_rb 1/cor_* 1/scale_md_v1 1/md_version 0/scale_md 1/v 0/.5/.5），
  无则零值，`has_been_set` 缺席按 true。非 finite/错形→`InvalidParams`（exposure 同式）。
- `has_been_set==false` → `resolve_defaults` 值 + params 的 `method`；`_get_method` 施于**全腿**
  （显式 0 → LENSFUN，任务书 §1.3 指定，产品无内嵌通道故 unset 限定无意义；越界值（如 99）存原值，
  五处派发走 `else→vig`（commit/process/tiling/modroi）/`FALSE`（distort），与 `commit.inc:59-68` 同形）。
  名末字节 NUL 保底；单色去 TCA 位并烘焙 `monochrome`（process 无 image 入参）；v 三件。
- `LENSFUN` 腿：`if camera[0]` → `FindCamerasExt(NULL, camera, 0)`，命中则 `crop=cam0.CropFactor`，
  否则 `crop=0.0`（fresh 轮 calloc 初值逐字，非 params.crop；同管重 commit 的 stale 不复制，点名偏离）；
  `if lens[0]` → `FindLenses(cam?, NULL, lens, 0)` + 拷贝 + TCA 覆盖（`while remove(0)` 等价清空 +
  `{LINEAR, Focal=0, r, b}`）；cam 中 + lens miss → `crop`=cam 值 + `owned=None` + bypass；
  `focal/aperture/distance/scale/inverse/target` 恒 params 直通；`do_nan` = 目标非矩形 && 目标 != 镜头类型
  （失配空镜 `Type=UNKNOWN` 入规则）；探针（`mask=ALL`/`force=FALSE`/`orig=full`，与 process 三元组的关系：
  commit 已剥 TCA 故 ALL 与 used 值 coincident）：`mods_done` 经哑 modifier（旁路守卫→0，同 `lens_probe_mods`），
  `autoscale` 经 camera 查询（camera 空/miss→-1.0；camera 中走 `_get_autoscale` 语义，lens 空/miss→1.0，
  同 `lens_probe_autoscale`）；`cam_found`=camera 查询命中，`lens_found`=lens 查询命中（拷贝保 `Maker`，
  旁路谓词 `!owned||crop<=0` 覆盖探针守卫三臂）。`ONLYVIGNETTE` = 无操作。无库/无命中→`owned=None` + `bypass` 位。
- notice：`RenderNotice::{CorrectionDatabaseMissing, CorrectionEntryUnmatched}`（`notices()` 由 `bypass` 映射；
  traits 非 `check-no-iop-names` 扫描根，命名自由）。

### Q5 process

- `pre_vignette = v_strength>0`（mask/`pass_mode` 恒假）；临时缓冲 `4*w*h` + 预处理（样条 f64 `tanh` 逐式、
  `hypot`、`mul_add` 对显式 `fmaf`）；`LENSFUN→_process_lf(data)`，`ELSE→copy_roi(data)`（拷**预暗角后 data**，
  `process_dispatch.inc:43`，4 通道全拷）。
- `_process_lf`：旁路谓词（`owned.is_none()||crop<=0`）→等尺寸拷；modifier 现建（`orig=rin.scale×full`，
  `reverse=d.inverse`，`used_lf_mask` 由烘焙单色去 TCA；`mods=GEOMETRY|SCALE|flags映射`）；网格串行建
  （无缓存、每 process 重建 = 对照架单轮；`coords←roi_out`，`vig←inverse?roi_out:roi_in`；step 8→1、
  `tol/noise`、`mixf` 早退逐字；step-1 网格 `data=NULL`，行循环经共享 `&Modifier` 逐行求值）。
- correct 臂：拷 `roi_in` 输入→tmp → vig 网格乘（`roi_in` 域）→ 有坐标臂则逐通道 `compute_sample` bicubic
  写输出（`clamp pi`，`do_nan` 非有限→0），无则 `memcpy` vig 后 tmp；reverse 臂：直读输入重采样写输出 →
  vig 网格乘（`roi_out` 域）。alpha：重采样臂显式写 0.0（对照架零初值），memcpy 臂 = 输入。
- 并行：`par_map_rows` 按输出行（行内 scratch `w*6` 堆分配，61MP 行 ≈0.23MB；对齐门内），行间零共享→逐位同串行。
- 61MP 瞬时：tmp 976MB + 坐标网 ≤23MB + 暗角网 ≤15MB + scratch ≈0.23MB×线程 ≈ **1.02GB**（不含管线 in/out）。

### Q6 ROI 与分块字段

- `roi_in`：`_modify_roi_in_lf` 串行转写（`orig=rout.scale×full`；`force=FALSE` 故 `reverse=d.inverse`；
  `mask=ALL` 不剥单色；边界四边逐点、NaN 跳过、`MAX/MIN/CLAMP` 逐式，`width=2` 经 raster 公开件）+
  `_modify_roi_in_vg` 恒等；派发：LF→lf，ELSE（含越界）→vg。`tiling()`：LF→`(4.5|v≠0则5.5, 1.5, 0, 4, 1)`，
  ELSE→`(2, 1, 0, 4, 1)`；显式 0 已归一为 LF；ROI 参数忽略。引擎全幅跑（`roi_in⊃roi_out` 即 `NoTiling`），
  `TILING_FULL_ROI` 分支归 B8-4b（任务书 §1.8 指定）。

### Q7 distort 钩子（stretch，最先舍；舍则门同步欠归 B8-4b）

- trait 加 `fn distort_transform(&self, _d: &CommitData, _p: &mut [f32]) -> bool { false }` +
  `distort_backtransform` 同形；lens 实现：旁路谓词或越界 method→false（不建 modifier），否则现建 modifier
  （`orig=full` 无 scale；transform `force=TRUE`，back `FALSE`，不对称逐字；单色剥 TCA）+ 逐点求值取
  `buf[0],buf[3]`，恒返 true。`distort_mask` 不做（CORE-DESIGN-TABLES 表行 51「否」，文件行 50）。

### Q8 测试夹具与门

- `crates/lightamer-iop-geom/tests/lens_oracle.rs`：钉子库同式路径 + B8-3 合成 64×48 平面逐式拷 +
  FNV-1a64 打印哈希；像素例输入形状（R5+RF50/E-P1+Samyang/DSC-R1）照抄 `lens_oracle.rs`（非 B81 五机身）。
- B83 §6 逐行归属：all/dist-only/tca-only/vig-only/inverse/scale-1.2/target-fisheye/tca-override/fish/r1/
  vig-only×4/lf+vig → 像素门对 `run_lens` 逐位（`max_abs==0` + 哈希）；commit/unset → commit 门对 `lens_commit`
  逐位（含 `mods_done`/autoscale/双命中/do_nan；`params_hash` 不比，任务书 §1 第 10 条）；miss → 恒等 + notice 门；
  roi/tiling → 全幅 + 16,12,32,24 门；distort 五点正/反 → distort 门（与 Q7 同步欠）；mask 行无覆盖（点名）。
- 默认值五机身 + 单色腿 + R1 腿 + sanitize 九串逐位；`correction=3` 腿不适用（无内嵌通道，点名非漏）。
  显式 method=0 → 产品内等于 method=1（语义门，对照架该腿中止无门）；method=99 → 等于 vig-only
  （process+tiling+modroi 对 `run_lens(99)`；`distort(99)=false` 钉于 distort 门，同步欠）。
  失配/无库恒等 + notice（无库测用默认源 + `remove_var`，他测全注入无竞争）。确定性双跑。顺序门：
  geom `MODULES` 按 (raw priority, tie) 断言 `scalepixels < lens < cacorrectrgb`。
- 网格双步长/filter 无产品门（process 内不可观测；`WARP_INTERP=Bicubic` 常量钉 + 像素逐位覆盖）。
  逐位依据：同静态 lensfun、同 `-ffp-contract=off` 语义（无隐式融合 + `mul_add` 对显式 `fmaf`/`mixf`）、
  网格串行同序；失位逐个溯源，不放宽。
## 2 评审意见 → 处置（ROUND1 NO-GO/5E+17M + ROUND2 NO-GO/3E+6M → ROUND3 GO/0）

| # | 处置 |
|---|---|
| E1 | commit 增探针：`mods_done/autoscale/cam_found/lens_found` 进 `LensCommit`（pub，下探读），哑 modifier 全尺寸现算，同 `lens_probe_mods/autoscale`；网格步长/filter 声明无产品门（§Q8）。 |
| E2 | 选共享 `&Modifier`：座位加 `unsafe impl Sync`（契约四 const 腿；上游 OpenMP 共享为据）；行循环 step-1 经共享 modifier 逐行求值，`buffer=FALSE` 逐字；内存估算不变。 |
| E3 | 座位加 `new_for_owned/initialize_for_owned(&OwnedLens)` 桥；Q2 契约重写为独占构造/共享只读；RAII 映射点名 `pipe.inc`。 |
| E4 | DESC 补 `flags=TILING\|TILING_FULL_ROI\|DISTORT`（`operation_tags()=IOP_TAG_DISTORT`，`lens.cc:313-322` 实证）；引擎全幅跑，`TILING_FULL_ROI` 分支归 B8-4b（任务书 §1.8 指定）。 |
| E5 | Q3/Q4 补三守卫（双空/`camera[0]`/`lens[0]`）+ 命中覆写 `target_geom`（`defaults.inc:100`）；`model[100]` 简化已证（首字节恒等）。 |
| M1 | 25 键（int5/text2/bool2/float16），设计全文改。 |
| M2 | 转写源改 `mixf.inc`（早退 + `fmaf`，早退可观测逐字转写）；`darktable.h:DT_FMA` 引证撤下（对照架为准，无争议）。 |
| M3 | 显式 0 → 全腿归一 LENSFUN（任务书 §1.3）；越界存原值、五派发 `else→vig`/`FALSE`（distort），与 `commit.inc:59-68` 同形；门各一。 |
| M4 | `correction=3` 腿点名不适用。 |
| M5 | Q8 改 B83 §6 逐行归属表；Q1 不转写表加 `_distort_mask_lf`；像素输入源点名 `lens_oracle.rs`。 |
| M6 | Q8 增 distort 五点门；与 Q7 同步欠。 |
| M7 | 一体机改两腿分写（A 首查 NULL→清空重查；B 查中 + 名空→最短写回）+ 直达路径。 |
| M8 | 三调用点列 `(orig, reverse, mask)`；`monochrome` 烘焙进 commit（process 无 image 入参）；modroi `mask=ALL` 不剥、distort 无 scale asymmetry 点名。 |
| M9 | 补 `coords←roi_out`/`vig←vroi` + 无缓存声明。 |
| M10 | 两臂分开逐式列，删“对称”；拷贝源点名预暗角后 data。 |
| M11 | `RenderNotice::{CorrectionDatabaseMissing, CorrectionEntryUnmatched}` + `bypass` 原因位 + `notices()` 映射。 |
| M12 | 点名 `with_db(Arc<LensfunDb>) -> SharedModule`。 |
| M13 | 补直通表：`crop` 失配→0.0（calloc 逐字）；余恒 params；失配 `Type=UNKNOWN` 入 `do_nan` 规则。 |
| M14 | autoscale 哑件列参（scale 1.0/mask ALL/force FALSE/inverse 透传/空名→1.0）。 |
| M15 | D10 十字段列出 + aperture/focal 直写声明。 |
| M16 | orig 两边同裁剪后尺寸，无偏差；注释修复本批接下。 |
| M17 | 引证逐条改（行号撤/补前缀/表行消歧/`§1.10`→任务书 §1 第 10 条/B83 审计式/`Model: c_int`/Terms 置零/scratch 0.23MB）。 |
| R2-E1 | Q4 补探针三元组（`mask=ALL`/`force=FALSE`/`orig=full`）+ ALL/coincident 说明；autoscale 改 camera 限定（空/miss→-1.0，camera 中→`_get_autoscale` 语义，lens 空/miss→1.0）；补 found 赋值式 + Maker/守卫对齐声明。 |
| R2-E2 | Q3 拆两层命中（cam→crop+scale；lens→geom；cam 中 + lens miss → geom 留 RECTILINEAR）。 |
| R2-E3 | crop 改 fresh 语义 0.0 + stale 不复制点名偏离；补 cam 中 + lens miss 部分命中行。 |
| R2-M1 | `Sync` 契约枚举四腿全名 + 产品并发仅两腿 + `GetAutoScale` 永不并发。 |
| R2-M2 | RAII 行补 `pipe.inc:1-6/8-23`；契约补发布后无 `&mut` 再借用。 |
| R2-M3 | Q6 补引擎全幅声明 + `TILING_FULL_ROI` 归 B8-4b。 |
| R2-M4 | Q7 补越界→false；Q8 的 99 门限 process+tiling+modroi，`distort(99)` 入 distort 门（同步欠）。 |
| R2-M5 | A 腿补 miss 前件 + 直达路径 + B 腿空源二态。 |
| R2-M6 | ①驳回（举证）：表行 51 = `distort_mask`「否」（文件行 50），评审两度误读文件行为表行；引证改“表行 51（文件行 50）”消歧。②补任务书 §1 第 10 条引证。 |

## 3 实现

### 座位（`crates/lightamer-lensfun`，只增 + 两处零行为改形）

- `ffi.rs`：`lf_lens_new/destroy/copy`、`lf_lens_add/remove_calib_tca` 声明 + `lfLensCalibTCA` 镜像
  （`Model: c_int`/`Focal`/`Terms[6]`）+ `LF_TCA_MODEL_{NONE,LINEAR,POLY3}`（0/1/2）。
- `db.rs`：`OwnedLens`（深拷贝 RAII：`copy_of/clear_tca/add_linear_tca` + `has_maker/model/lens_type/
  min_focal/min_aperture/has_tca_calibration` 只读件，`Send+Sync`）+ `find_cameras_ext/find_lenses_ext`
  （显式 `sflags`；旧 `find_*` 委托 `LOOSE`，零行为变）+ `Lens::model_raw`（多语言 Model 的 raw 默认段，
  见偏差 D8）+ `LensfunError::LensAllocFailed`。
- `modifier.rs`：`new_for_owned/initialize_for_owned(&OwnedLens)` 桥（`new/initialize` 委托同体私有函数，
  零行为变）+ `unsafe impl Sync`（契约：并发仅四 const apply 腿）+ `sample_vignetting`（0.5 填 + 色彩腿 +
  翻倍，`grid_eval` 形；行步长用真字节宽，高恒 1 故与上游的 `4*n` 等值）。
- 守卫（`tests/fields.rs`，4 新测全绿）：TCA 镜像表头顺序 + 尺寸偏移；`sflags=0` 命中（R5/7RM5 中、X2D 缺、
  RF50 中）；拷贝保字段 + TCA 行为回环（arm→clear 不 arm→add 重 arm；空池指针恒非空故不用 NULL 断言）+
  R1 定焦头 raw/resolved 分歧钉（`model_raw` 默认段 vs `model()` 的 `"fixed lens"`）。
- `README.md` 追加一条（B8-4a 增补段）。

### 层内依赖与链接

- `xtask/src/layers.rs`：`INTRA_LAYER_ORDER` 加 `["lightamer-lensfun", "lightamer-iop-geom"]` + 注释一句；
  `crates/lightamer-iop-geom/Cargo.toml` 加 path 依赖；`Cargo.lock` 仅增该边（1 行）。
- 链接：`cargo build -p lightamer-cli` 直通，`apps/lightamer-cli/tests/lens_link.rs`（X-T5 真标定对渲染，
  钉子库经 `LIGHTAMER_LENSFUN_DB` 注入）绿——座位 `rustc-link-lib` 向正常 Rust 依赖传播无碍，B8-3 的不传播只
  发生在对照架自编 C++ 直调 lensfun 的形态；座位零改（见偏差 D9）。

### 产品转写

- `crates/lightamer-raster/src/interpolation.rs`：`compute_sample`（单通道 `502-574` 转写，复用 taps/
  upsampling/mirror 私有件）+ `half_width` 提 `pub` + `BadLane` 变体 + 与 `compute_pixel4c` 逐 lane 交叉测。
- `crates/lightamer-iop-traits/src/notice.rs`：`CorrectionDatabaseMissing`/`CorrectionEntryUnmatched`。
- `crates/lightamer-iop-traits/src/image.rs`：`RawFacts.p_width/p_height` 注释改裁剪后（值不动）。
- `crates/lightamer-iop-geom/src/modules/lens/`：`mod.rs`（DESC/25 键/`LensCommit[pub]`/trait 全实现/
  `_process_lf` 双臂/modroi/copy 三式）+ `params.rs`（读取/回落/sanitize/默认值/自动缩放）+ `grid.rs`
  （网格七函数 + 对齐 scratch）+ `vignette.rs`（样条三函数）+ `db.rs`（句柄解析）。行并行经 rayon
  （行互斥，逐位同串行）；61MP 瞬时 ≈ tmp 976MB + 网格 ≤38MB + 行 scratch ≈0.23MB×线程。
- 门：`crates/lightamer-iop-geom/tests/lens_oracle.rs`（17 测）+ `lens_perf.rs`（X-T5 整幅计时，`#[ignore]`）+
  `apps/lightamer-cli/tests/lens_link.rs`（产品二进制链接门）。
- 舍：Q7 `distort_*` 钩子（trait 默认实现 + lens 实现 + distort 门同步欠，归 B8-4b；对照架 `lens_distort`
  行为已钉，本批零回归面）。

## 4 门用例表

像素哈希 = FNV-1a64@f32 bits（`--nocapture` 实测；ours == theirs == B83 钉值，全逐位）：

| 用例 | ours | theirs | 探针（对照侧） |
|---|---|---|---|
| all | `25d053c2e5ee74bd` | 同左 | mods=0x0b autoscale=1.0027083 |
| dist-only | `cb959459fa0478bc` | 同左 | 0x08 / 1.0017066 |
| tca-only | `0e8763e74a30c402` | 同左 | 0x01 / 1.001 |
| vig-only | `f279c1b3a07371a3` | 同左 | 0x02 / 1.0 |
| inverse | `daf8e0b0bd3fde32` | 同左 | 0x0b / 0.99800295 |
| scale-1.2 | `5bee462beee8a9b8` | 同左 | 0x2b / 1.0027083 |
| target-fisheye | `538424f273dc18e0` | 同左 | 0x1b / 1.0623456 |
| tca-override | `438bd6a65914e12d` | 同左 | 0x0b / 1.0027083 |
| fish | `9929ff3ee03a1b15` | 同左 | 0x1b grid=1/1 |
| r1 | `0837dc18c605aaaf` | 同左 | mods=0（= 输入，恒等） |
| vig-only s∈{0,.25,.5,1} | `0837dc18…/163286c5…/04ce5038…/35f2144f…` | 同左 | mods=0；s=0 恒等 |
| lf+vig | `fdb0b6f4269f9e4d` | 同左 | mods=0x0b |
| method-99 | （门内逐位比对，无独立钉值） | — | 等于 vig-only 形 |
| miss | = 输入（逐字节） | 同左 | + `CorrectionEntryUnmatched` |
| no-db | = 输入（逐字节） | 无对照腿 | + `CorrectionDatabaseMissing` |
| vig + no-db | ≠ 输入（渲染） | 无对照腿 | notice 空（E3 处置） |

默认值（五机身 scale / flags 全逐位）：A7R5 1.0116483/7、Z8 1.0140821/7、5D3 1.002001/7、
GFX100S 0.9999298/7（crop 0.79 库覆盖）、X-T5 1.002001/7（crop 1.534 库覆盖）；单色腿 flags=6；
R1 腿 lens 回写 `"DSC-R1 & compatibles (Standard)"`、crop=1.68、scale=1.001、geom=1；sanitize 九串逐位。

commit 探针（逐位）：RF50（method 1/flags 7/v=[0,.5,.5]/双命中/crop 1/focal 50/aperture 8/
distance 10/geom 1/nan F/tca F/mods 0x0b/autoscale 1.0027083）+ 单色去 TCA + TCA 覆盖 +
失配（autoscale -1/mods 0）+ 部分失配（lens 中/cam 缺/crop 0/autoscale -1/mods 0）+
unset 反馈腿（vig 与 LF 双法）+ 内嵌回落（= method 1 全字段）+ 99（存 99/mods 0）。

ROI/tiling：全幅 0,0,64,48 恒等；子框 16,12,32,24 → 14,10,34,26；子框 17,13,30,22（E2 分数门，
对照值由门内实时比对）；tiling lf=[4.5,1.5,0,4,1]、+vig 首项 5.5、vg=[2,1,0,4,1]；
99 与 vig 同值、roi 恒等。顺序：geom `MODULES` 双链均 `scalepixels < lens < cacorrectrgb` 邻接。
确定性：每像素例双跑逐位等。计时：X-T5 7728×5152（39.8MP）release 中位 1705.1ms =
42.827ms/MP（10 线程，机器不安静 load ~7 + swap 11GB → `UNRELIABLE`；网格构建串行保对照逐位，
行循环并行——网格填充并行化（值独立，逐位安全）留后波）。

## 5 全套校验

- `Scripts/machine-guard.sh` → GUARD PASS（设计前 free 71%、构建前 71%、校验前 free 60%/59%，heavy=0）。
- `cargo build --workspace --all-targets --locked` → 0 警告 0 错误（2m56s）。
- `Scripts/rust-test.sh` → passed **1241** / failed **0** / ignored **24**（基线 1218/0/23；
  +23 = 17 lens_oracle + 1 lens_link + 4 fields + 1 raster，+1 ignored = lens_perf；修前轮 1240，
  自审处置增 `commit_partial_miss_leg` 后终轮 1241）。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` → 零警告（初轮 4 私有模块文档链接错，
  改代码段式后绿，终轮随套件重跑确认）。
- `cargo xtask layers` → 31 包 OK；`check-order-sync` → 97 模块 OK；`check-no-iop-names` → 4 根干净；
  `cargo deny check` → advisories/bans/licenses/sources 四项 ok。
- 17 模块 `extract.sh <mod> --check` → 全 OK（零非 OK 行）+ `--pincheck` → `PINCHECK OK`；
  `git status` 下 `crates/lightamer-oracle/` 与 `external/` 干净。
- `cargo test -p lightamer-lensfun` → 全绿（fields 6 含 3 新测）；`-- --ignored` → 1 passed（A/B 探针）。
- `cargo test -p lightamer-oracle --test lens_oracle` 三遍 → 16/16 ×3（1 ignored 同前）。
- 本批门三遍 → 17/17 ×3（并行零抖动）。
- `develop_gate`（61MP release `--ignored`）→ **未跑**：`sysctl vm.swapusage` 已用 11.1GB（≥ 8.5GB 门），
  按规则不跑、不重试、不杀他人进程；默认链证明改由七 demos 承担。
- 七 `Scripts/rust-*-demo.sh` → 全 `ALL GREEN`。
- 计时探针（X-T5 39.8MP release `--ignored`）→ 中位 1705.1ms = 42.827ms/MP（10 线程；
  load ~7 + swap 11GB → `UNRELIABLE`；如实记录）。

## 6 偏差 / 挂账 / 风险 / 自审处置 / 验收清单

### 偏差（任务书预判 vs 实读源码）

- D1 单色旗位置：任务书 §1.4 称在 `PipeState`（`state.rs:270`）——实读 `PipeState` 无单色字段，
  单色只在 `image.raw`（`RawFacts.monochrome/monochrome_bayer`；`state.rs:270` 是测试固件行）。
  转写从 `image.raw` 读（exposure 同式），`commit` 烘焙进件（`process` 无 image 入参）。
- D2 `compute_sample` 不存在：任务书 §1.11 称产品已有 `compute_sample`——实读 raster 只有
  `compute_pixel4c`（同坐标四通道，不适用 TCA 分通道采样；头注点名 `compute_sample` 未转写）。
  本批转写之（复用 taps/upsampling/mirror 私有件）+ 与 `compute_pixel4c` 逐 lane 交叉钉。
- D3 `mixf` 早退：评审 R1-M2 指正——对照架 `mixf.inc` 含 `a==0/1` 早退 + `fmaf`（`a==1` 臂可观测，
  不得化简），转写逐字。另：`refs/dt-master` 工作树检出在 `679d594f5d`（其 `math.h` 的 `mixf`
  无早退）；钉点 `0217b5f1d5` 的 `git show` 与 `mixf.inc` 一致（有早退）——偶发工作树读数一律以
  `git show` 复核，关键引证（单色谓词/`imageop.c:404`/tags+flags/bicubic 宽）均已按钉点复核。
- D4 `find` 的 `sflags`：座位旧 `find_*` 硬编码 `LOOSE`，上游 lens 路三处全传 `0`——座位增
  `find_*_ext`（旧函数委托，零行为变），转写全传 `0`（`sflags=0` 命中由座位测试钉）。
- D5 commit 不读 `params.crop`：`d->crop` 只由机身命中写入（失配留 calloc 0），params/defaults 的 crop
  只喂自动缩放哑件——转写同形（`Effective.crop_param` 仅此一用）。
- D6 暗角腿提交件全零：`ONLYVIGNETTE` 时上游只写 method/flags/hash/v 三件，Lensfun 标量全留 calloc 0
  （含 `inverse/scale/crop/focal/aperture/distance/target/do_nan/tca_override`）——转写同形；
  自动缩放探针仍跑（用有效名查库）。
- D7 未设置腿的非 D10 零：`default_params` 除十字段外全 calloc 0（`v_radius/v_steepness` 为 0 非 0.5，
  `tca_r/b` 为 0）——转写同形；门经 image_defaults 反馈构造对照集。
- D8 多语言 Model 读 raw：R1 定焦头三段 Model 下 `lf_mlstr_get`（C 语境 → en）得 `"fixed lens"`，
  而上游 `strlen/strlcpy` 读 raw 默认段（`"DSC-R1 & compatibles (Standard)"`）——座位增
  `Lens::model_raw`，最短写回走 raw（座位测试钉分歧）。
- D9 链接传播：B8-3 记座位 `rustc-link-lib` 不向对照架传播——产品侧（经座位 rlib 的 Rust FFI 调用）
  直通无碍（`lens_link` 为证），座位零改。推测（未深究）：不传播只发生在下游自编 C++ 产物直调
  lensfun 符号的形态（链接编排差异）；事实记录于此，不断言机制。
- D10 空 TCA 池指针非空：`while remove(0)` 清空后 `CalibTCA` 仍为非空的 `[NULL]` 数组（上游同式）——
  清空不断言 NULL，改 TCA 实际 arm 行为回环。
- D11 对齐门：上游 modroi/grid 以奇数 `k` 传 8-mod-16 未对齐缓冲进 lensfun；ARM64 自建库
  `VECTORIZATION_SSE` 未定义（config.h 实证），全走标量腿，对齐恒不影响数值——转写用复用对齐
  scratch（过座位 `check_aligned` 门），逐位门为证。
- D12 键数 25 非 24：任务书 §1.4/B83 称 24 标量——实数为 int5/text2/bool2/float16 = 25（评审 R1-M1）。
- D13 `params.crop` 缺键回落 0.0：无 `$DEFAULT`，零值（D5 故只影响哑件）。

### 挂账

- B8-4b：`distort_transform/distort_backtransform`（trait 默认实现 + lens 实现 + 五点正反门；设计 Q7
  成稿可直接提用）+ `TILING_FULL_ROI` 分支 + 本批 `lens` 进默认链的评估。
- `legacy_params` 归 B12（本批未碰）。
- 内嵌元数据路径不做（A-36；`correction != 0` 腿在产品侧无输入通道，点名非漏）。

### 风险

- 钉子库演进：门钉死当前子模块钉点（948/1304/49 + R5/7RM5/X2D + RF50/R1/E-P1/Samyang 查询语义）；
  lensfun 重 pin 须同步跑门。
- 全幅瞬时内存：61MP 下 tmp 976MB + 网格 ≤38MB（release 计时探针实测 RSS 待回填）；引擎全幅跑，
  与测试宿主 8G 门在同一量级但不同时发生（lens 不在默认链）。
- `tanh`/`hypot` 逐位依赖同机同 libm（产品与对照架同机编译运行；跨机不承诺——仓库既有口径）。

### 自审处置（`B84a-review.log`：FAIL / 3 error + 7 minor；复审日志原文不动，当批全处置）

| # | 处置 |
|---|---|
| E1 | lens 腿解嵌套（`Option<&Camera>`，miss 传 `None`）；`commit_lf` 改 `Result`（M5 同批）；增 `commit_partial_miss_leg` 门（lens 中/cam 缺/crop 0/autoscale -1/mods 0 逐位）。门绿。 |
| E2 | modroi 先截断原点再算宽高（逐字）；roi 门增 `(17,13,30,22)` 分数子框。门绿。 |
| E3 | 暗角腿 `bypass` 恒 `None`；no-db 门增 vig 渲染 + notice 空断言。门绿。 |
| M1 | `Maker` 守卫（无 Maker 命中按失配；`lens_type` 取自借用句柄以保 `do_nan` 逐字）；shipped 数据全带 Maker，门不可达，属硬化。 |
| M2 | 保留 char-boundary 截断（`String`/`&str` 通道无法表字节切分；ASCII 与上游一致，钉子数据全 ASCII）。注记偏离。 |
| M3 | `v` 三元组/tiling 因子/确定性双跑/三处恒等全改 `to_bits` 逐 lane（`assert_gate`）；`-1.0` 哨兵等精确字面保留 `assert_eq`。 |
| M4 | `LensCommit.owned` 改私有（内部两读点不变，门读探针不受影响）；`Sync` 契约注记 `get_mut` 禁区。 |
| M5 | `copy_of` 失败透传 `PipeError::Backend`（`commit_lf` 改 `Result`，调用点 `?`）。 |
| M6 | 保留 `RoiMismatch` 硬化（上游该臂 UB；`modroi` 恒等保证不可达）。注记偏离。 |
| M7 | 保留 `ApplyFailed → Err` 严格化（上游忽略返回值；armed 位保证可达域内恒成功）。注记严格化。 |

处置后重跑：`lens_oracle` 17/17（含新门）、全仓 clippy `-D warnings` 零错、`cargo fmt --check` 绿、
终轮 `rust-test.sh`（见 §5）。

### 验收清单

- [x] 设计三轮评审收敛（ROUND3 GO/0，`B84a-design-review{,2,3}.log`），实现前无代码落地
- [x] 座位补齐 + 两道守卫 + README（`lensfun` 测试全绿，含 ignored A/B 探针）
- [x] 层内链 + `Cargo.lock` 单边 + CLI 产品二进制链接门绿（座位零改，D9）
- [x] `p_width/p_height` 注释修复（值不动）
- [x] 模块五文件 + 17 产品门全绿（三遍零抖动）+ 计时探针（UNRELIABLE 如实标）
- [x] 全套校验绿（§5）：构建/套件 1241/0/24/doc/layers/order-sync/no-names/deny/extract×17+pin/demos×7；
  develop_gate 未跑（swap 11.1GB ≥ 8.5GB 门，如实记录）
- [x] 对照架与 `external/` 零 diff（extract 全 OK + git status 干净）
- [x] 自审 FAIL/3E+7M 当批全处置并重验（本节上表）
- [x] 文档纯追加（geom README 一行、NOTICE B8-4a 段、LICENSE-AUDIT §33；§29/§32 未动）
- [x] 报告无「待填」；双提交（`refs #32`，不 push）+ 临时产物清理
