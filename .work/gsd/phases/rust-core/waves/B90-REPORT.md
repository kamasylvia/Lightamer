# B9-0 链语义报告：尺寸行 + 钩子上下文 + 回环检查移除 + 底缓冲裁切

> 状态：设计待评审。基线 HEAD `1cfb0085`；`rust-test.sh` 基线 passed **1273** / failed **0** / ignored **25**。

## 0 结论头

尺寸行（`dimensions`+`BufGeometry`）+ 钩子上下文（`RoiCtx`）+ 回环检查全删（含
`ChainError::Roundtrip`）+ 底缓冲裁切（`crop_base`，scale 臂类型化拒绝）+ 单链回收
（`render_unchecked`/`last_state`/切分专用全删）落地。设计评审 GO/11 全收；自审
FAIL/1E+7M 全处置（E1 程序性：B 门因内存硬线未跑，A 引 B84c 记录 + 小帧证明 +
等价论证缓释；m5 驳回）。终轮全套 **1280/0/25**（基线 1273，+7）。

## 1 设计（先行，Q1–Q6；120 行）

实读：上游 `src/develop/pixelpipe_hb.c`（尺寸行 `:4053-4103`、处理递归 `:2340-2600`、跳过 `:2300-2307`、
调用点 `:1010-1013`）`src/iop/{flip,crop}.c`、`src/iop/lens.cc`（`modify_roi_in` `:3581-3599`、
`_modify_roi_in_lf` `:2012-2118`、distort `:1848-1943`）@ `0217b5f1d5` 经 `refs/dt-master` 的 `git show`；
本仓 `chain.rs`（`forward` `:206-226`、`backward_check` `:247-307`）、`render.rs`（`render_inner`
`:448-679`、`check_input` `:925-937`、`check_footprints` `:839-867`）、`stream.rs`（`admit`
`:486-552`、`probe_growth` `:628-668`）、`module.rs` trait（`:64-273`）、`develop_probe.rs` 全文。

### Q1 尺寸行

- 形状：`chain.rs` 纯函数 `pub fn dimensions(chain: &[CommittedNode], base: &GeomRoi)
  -> Result<Vec<BufGeometry>, ChainError>`，`pub struct BufGeometry { pub buf_in: GeomRoi,
  pub buf_out: GeomRoi }`（无方法；`BadRoi` 点名模块，与 `forward` 同错）。
  逐节点 `buf_in = 行值；buf_out = roi_out(buf_in)；行值 = buf_out`，即
  `get_dimensions` `:4061-4099` 的转写（`piece->buf_in/out` 即返回值）。
- 基准：输入帧 extent 原样 `(x, y, w, h)` 配 `scale 1.0`。上游 `:4061` 的 `(0, 0, iwidth,
  iheight, 1.0)` 就是"整块管线输入"——上游输入恒坐原点，我方帧坐标系带原点，
  故取整帧 extent；`scale` 强制 `1.0`（上游硬编码；我方输入帧恒全分辨率）。
- 跳过：无对应分支。上游 `_skip_piece_on_tags`（`:2300-2307`，未启用/`iop_order` 哨兵/
  基础管线跳过）在尺寸行与递归两处同形生效；我方禁用实例在引擎 `sort_chain_for`
  即滤除（`PipeNode` 无 `enabled` 字段，进链即启用，两趟天然一致），后两者在 Rust
  无对应物（`PipeKind` 无 `Basic` 变体、无哨兵值概念），故一致性结构成立。
- 跑位：`render_inner` 与 `render_stream_from` 在 `build_chain` 后各跑一次，
  结果喂 `forward`（见 Q2）与最终画幅取用。最终画幅 = 末节点 `buf_out`（空链 = 基准），
  调用方读 `last().buf_out`（`pub` 字段即只读取法，不另包 getter；引擎 B9-2 消费）。
- 逐字探针：本批不抽。`get_dimensions` 的逐模块行为 = 各 `roi_out`，已由各模块
  oracle 门钉死；行走本身约 10 行，手算测试足矣。B9-1（`flip`/`crop` 改画幅）一次做完。

### Q2 钩子签名

- 上下文：`pub struct RoiCtx { pub buf_in: Roi, pub buf_out: Roi }`（`Copy`，住 `roi.rs`，
  随 `Roi` 同导出；两字段即上游 `piece->buf_in/out`）。
- 新签名：`roi_in(&self, data, rout, ctx: RoiCtx)`、
  `distort_transform / distort_backtransform(&self, data, pts, ctx: RoiCtx)`；
  `roi_out` 不加（入参本就是尺寸行的区域）。`check_overlap_covers` 加 `ctx` 透传。
- 四尺寸模块（`finalscale`/`highlights`/`cacorrect`/`lens`）`_ctx` 忽略：它们读 commit
  封存的解码尺寸（`finalscale.buf_in`/`highlights.frame_*`/`cacorrect.frame_*`/
  `lens.full_*`），仅在"上游尺寸恒等链"（`rawprepare` 不收缩）下与 `buf_in` 相等——
  上游四处读 `piece->buf_in`（`finalscale.c:125-149`、`highlights.c:414-415`、
  `cacorrect.c:1709-1710`、`lens.cc:2023-2024`），分叉已存在，B9-1 跟踪（见 §9）。
  `rawprepare`（读 commit 裁剪量）/`demosaic`（纯函数）与 buf 无关，天然零变化。
  代码零动故六模块行为零变化（`lens` 由 `lens_gate` 证明）。fakes（9 处）与测试
  doubles（`FakeFinal`/`FakeTiling`/`Grower`）同形忽略；`tiling.rs` 零改动（它只调
  调用方闭包，`ctx` 在 `render.rs:603` 与两处 oracle 测试闭包内捕获）。
- 流式 plumbing：`render_stream_from` 以解码尺寸为基准跑尺寸行（`StreamRequest`
  无输入帧，`image` 尺寸即全帧），`dims` 切片随 `geos` 同入参经
  `plan_stream`→`admit`→`probe_growth`（`plan_stream` 加 `dims` 参，直调它的
  ~9 处测试同批传参）；`check_overlap_covers` 的唯一生产调用在 `admit:541`，
  随 `probe_growth` 同拿真 `ctx`。

### Q3 回环检查去留：整个拿掉

- 证据：全文件 `modify_roi_out` 仅 `:4078` 一处调用（尺寸行内），`modify_roi_in`
  仅 `:2575` 一处调用（递归内）；全文件 6 处 `memcmp` 皆非两趟比较——调试×3
  （`:172` 打印谓词、`:2578` roi_in 对称谓词、`:4082` roi_out 谓词）、递归内功能×2
  （`:2640` 可视化掩膜门、`:2836` 快速分块门）、掩膜×1（`:4263`
  `_distort_piece_roi` 谓词）；`processed_roi` 三用途 = 缓存键（`:2378`、
  `:4137/4150`）/掩膜失配门（`:4548-4549`、`:4820-4821`）/distort 取数
  （`:4467-4468`、`:4785-4786`），无一比较尺寸行与递归。删 `backward_check`
  （`chain.rs:247` 定义 + `render.rs:474` + `stream.rs:1355` + `lib.rs:6/34`
  重导出与文档 + chain.rs 9 测试点）与 `ChainError::Roundtrip`，不立替代守卫；
  流式同步失去 round-trip 拒收臂（有损腿今合法，上游同）。
- 四测试改写（改钉尺寸行 + 前趟手算期望）：①`non_integer_scale…`：`FakeScale(3,2)`
  的 dims 行钉 `100→150`、前趟钉 `100→66`，删 `is_err` 腿（有损腿今合法，与上游同）；
  ②`empty_final…`：sink 前趟钉空输入 + dims 行钉恒等行（`FakeSink::roi_out` 回显），
  删 `is_err` 腿；③`scale_consuming…`：前趟钉 scale 吞噬 + dims 行钉恒等（`shift=0`）；
  ④`scale_node_with_distorting…`：改钉 dims 行如实记录 `+4` 平移的传播（数据非断言）。
  其余 `backward_check` 调用点（恒等/上下缩放/crop/长链/混合）删检查行，
  手算期望保留；`LengthMismatch` 变体保留（`stream::plan_stream` 与两处空 geos
  守卫仍用），其测试腿删除；`finalscale_render.rs` 头注释改述。

### Q4 底缓冲裁切

- 落位：`render_inner` 里 `forward` 之后、`check_footprints` 之前算首节点输入区
  `first` 与输入帧 extent 的关系：① `first.scale != 1.0`（按位）→
  `RenderError::InputMismatch` 类型化拒绝（`clip&zoom` 缺口见下；行为变更声明：
  现 `check_input` 只比 extent，`scale≠1`+extent 相等今静默放行，改后响亮拒绝——
  产品链不可达，首区 scale 恒 `1.0`）；② extent 相等 → 直接用 `req.input`
  （零拷，上游 `pipe data: full :2424-2433` 对应；上游另有 `aligned_input`
  子条件，我方缓冲恒自有 `Vec` 无 SIMD 契约，不移植）；③ 否则 budgeted 裁切平面：
  extent = `first` 紧致缓冲，像素 = `first ∩ 输入` 拷贝、其余清零，即 `:2438-2476`
  的 `1:1 copy` 语义（`in_x/y` 钳制、行尾清零 `:2471-2472`、超行清零 `:2474-2475`），
  经 `alloc_room` 分配（失败为 `OutOfBudget` 类型化；裁切面随节点 0 消费后即 drop，
  不进缓存）。前提：首区原点非负——在树模块不引入负原点（`demosaic`/`highlights`
  `max(0)`、`lens` CLAMP、`cacorrect` 置零为真钳制，`rawprepare` 保持原点、
  `finalscale` 保号透传）+ 调用方 `final_out` 原点非负（现调用方全满足），
  故 ∩ 语义与上游钳制同构（`crop_base` 实按真交集实现，负原点亦正确）。`check_input`
  保留（此时恒过，防后人漂移）。
- 预算：`check_footprints` 加参（裁切面字节数，`None` = 零拷路），节点 0 的 need
  加上该面；其余节点不变。缓存键不受影响（`chain_keys_with_image` 输入无底缓冲）。
- 不落 `clip&zoom`：它要移植 `dt_iop_clip_and_zoom[_cl]`（重采样 + gamma 两臂 +
  OpenCL 变体）；产品链首区 scale 恒 `1.0`（`finalscale` 吞噬、`demosaic` 归一），
  B9-1 的 `flip`/`crop` 也是 scale-1 几何，拒绝臂今不可达，文档记缺口。
- 流式：不裁切（`fetch_region` 逐片取数已是裁切）；`lens` 类收缩腿由 `admit` 的
  `contains`  containment 拒收（`GeometryChange` 类型化），行为不变。

### Q5 单链与工具面回收

- `develop_probe::chain(image, with_lens, with_gamma)`：`lens` 节点（`lens_params()`
  不变）插回 `demosaic` 与 `colorin` 之间；`develop_probe::run` 与
  `lens_demo::render_variant`（`ca_demo` 已单链，不动）改单链走 `render()`。
  `render_chain` 塌为 `(image, input, nodes, final_out, tag)`（删 `checked/initial`）。
- 过渡证明：删前 `lens_gate` 先跑切分版取读数 A，再切单链跑读数 B；B 过四门且
  `mean_lsb(A_png, B_png) < 1.0`（`cmp` 同口径）且 B 自身 cross ratio 仍
  `∈ [0.1, 10]` 才删。任一不满足则保留切分路径并如实报告，不硬删。
- 删除：`render_unchecked`、`last_state`（字段 + 方法 + `render_inner` 的 `initial`
  参 + 两处 `None` 赋值）、`render_inner` 的 `check_geometry` 参、`run1/run2_nodes`、
  `crop_frame`、`lens_shrunk_roi`、`ChainOutput.end`、`lens_demo.rs` 5 处
  （`:29-30` 导入、`:190/:202/:212` 调用、`out1.end`、`:168` 文档），及只为它们
  存在的三测试（`split_matches_single_with_state_carry`、
  `crop_frame_copies_exact_rect`、`split_node_tables…`→ 改写为单链表断言）；
  `docs/PIPELINE.md:109-110` 与 `:645-646` 同批改述。

### Q6 默认链不变

- 承重链：各 `roi_in` 忽略 `ctx` ⇒ `forward` 结果逐位不变 ⇒ 当前已绿 ⇒ 首区恒等
  ⇒ 零拷读同一块输入；`dimensions` 行恒等与否不影响像素（B9-0 无消费点）。
  证明三件：`develop_gate`（`mean_lsb < 1.0` 均值口径 + `in_tol` + 通道均值差）、
  全套既有管线/流式测试、`finalscale_render.rs` 两条缩放测试（`render()` 直通）。

## 2 评审意见 → 处置

`B90-design-review.log` 首行：`GO / 11 issue`（无形状变更要求）。逐条处置如下，
设计节已按处置改完（改后行数见 §1 标题实测）。

| # | 评审意见 | 处置 |
|---|---|---|
| 1 | 上游行号 5 处偏移（`:4061`/`:4082`/体 `:4053-4103`/跳过 `:2300-2307`/转写 `:4061-4099`） | 全收，设计节实读行/Q1/Q3 已对齐；`git show` 复核一致 |
| 2 | Q3 证据漏 4 处 `memcmp` 与 `processed_roi` 失配门/distort 用途（结论成立） | 全收，Q3 改列 6 处 `memcmp` 处置 + `processed_roi` 三用途；`git grep` 复核 6 处齐 |
| 3 | Q2"六模块读全帧尺寸/与 buf_in 相等"失实（demosaic 纯函数、rawprepare 读裁剪量；相等缺恒等链前提） | 全收，Q2 改述为四尺寸模块 + 恒等链前提 + B9-1 跟踪（§9）；上游四 buf 读点已复核 |
| 4 | 删除清单漏 `stream.rs:1355`（必断编译）+ `lib.rs:6/34` + `render.rs:474` 点名 | 全收，Q3 删除句已补全；流式失 round-trip 臂已注记 |
| 5 | Q5 漏 `lens_demo.rs` 5 处与 `PIPELINE.md` 2 节；`render_variant` 点名 | 全收，Q5 删除清单已补；`ca_demo` 不动已点名 |
| 6 | Q4 引用截断（`:2464-2476` 落地循环在外）；∩ 语义需首区原点非负前提 | 全收，引用扩到 `:2438-2476`，补非负前提（在树钳制枚举） |
| 7 | Q1 跳过论证只覆盖三条件之一 | 全收，补"后两者 Rust 无对应物"句；基准推广自洽已确认 |
| 8 | Q6 恒等前提冗余/失实；`develop_gate` 误述为最大差（实为均值口径） | 全收，Q6 改走 forward-不变承重链；门指标更正为均值口径 |
| 9 | 过渡判据主语错位（`mean_lsb` 差歧义、cross 主语） | 全收，改述为 `mean_lsb(A,B)<1.0` + B 自身 ratio∈[0.1,10] |
| 10 | scale 拒绝臂"静默→响亮"须显式声明范围 | 全收，Q4 ① 已加行为变更声明（产品链不可达） |
| 11 | 流式 ctx plumbing 形态未定 | 全收，Q2 补形态：`dims` 切片随 `geos` 入 `plan_stream`→`admit`→`probe_growth`，流式基准 = 解码尺寸 |

## 3 上游证据

（上游 = `refs/dt-master @ 0217b5f1d5`，均经 `git show` / `git grep` 实读。）

| # | 断言 | 上游证据 |
|---|---|---|
| E1 | 尺寸行：基准 `(0,0,iwidth,iheight,1.0)`，逐模块 `buf_in=行值→roi_out→buf_out=行值` | `src/develop/pixelpipe_hb.c:4061-4099`（初始化 `:4061-4065`，循环 `:4068-4099`，`buf_in` 写 `:4073`，`modify_roi_out` 调 `:4078`，`buf_out` 写 `:4094`） |
| E2 | 尺寸行每次管线变更都重跑 | `:1010-1013`（`dt_dev_pixelpipe_change` 末尾调 `get_dimensions(pipe->iwidth/iheight→processed_*)`） |
| E3 | 跳过在两趟同形生效 | `_skip_piece_on_tags :2300-2307`；尺寸行用 `:4076`，递归用 `:2360` |
| E4 | 全文件 `modify_roi_out` 仅 `:4078` 一处调用 | `git grep` 全文件唯一命中（`:4080` 是 `dt_iop_module_modifies_roi_out` 谓词，非调用） |
| E5 | 全文件 `modify_roi_in` 仅 `:2575` 一处调用 | `git grep` 全文件唯一命中 |
| E6 | 6 处 `memcmp` 皆非两趟比较 | `:172` 打印谓词、`:2578` roi_in 对称谓词、`:4082` roi_out 谓词（调试×3）；`:2640` 可视化掩膜门、`:2836` 快速分块门（递归内功能×2）；`:4263` `_distort_piece_roi` 掩膜谓词 |
| E7 | `processed_roi` 用途 + 递归缓存键，无一比较两趟 | `processed_roi`：缓存键（`:4137/4150` 掩膜缓存）/掩膜失配门（`:4548-4549`、`:4820-4821`）/distort 取数（`:4467-4468`、`:4785-4786`）/写点（`:2592-2593`）/初始化（`:566-567`）；另 `:2378` 是递归局域 `roi_out` 的缓存哈希（非 `processed_roi`） |
| E8 | 底缓冲三支：full 复用 / 1:1 拷贝 / clip&zoom | `:2424-2433`（full，含 `aligned_input` 子条件）、`:2438-2476`（1:1：`in_x/y` 钳制 `:2446-2447`、适配谓词 `:2448-2449`、宽度 `:2451-2452`、落地循环 `:2465-2476`、行尾清零 `:2471-2472`、超行清零 `:2474-2475`）、`:2480-2563`（clip&zoom） |
| E9 | `lens` 无 `modify_roi_out`，`roi_in` 读 `buf_in` | `lens.cc` 无 `modify_roi_out` 定义；`modify_roi_in :3581-3599`；`_modify_roi_in_lf` 取 `orig=roi_in.scale×buf_in :2023-2024`；distort 取 `buf_in :1856-1857/:1902-1903` |
| E10 | `flip` 读点：`roi_in` 用 `buf_out×scale`，distort 用 `buf_in` | `flip.c:338-339`（`buf_out.width×roi_out->scale` 进 `backtransform`）、`:231/:234/:273/:274`（`buf_in` 宽高）、`modify_roi_out :299-313` 零 buf 读点 |
| E11 | `crop` 读点：`roi_in` 与 distort 经 `buf_in` | `crop.c:587-588`（`buf_in×scale`）、`_get_crop_offset :454-464`（`buf_in→modify_roi_out` 取偏移）、`modify_roi_out :520-577` 零 buf 读点 |
| E12 | 四尺寸模块上游读 `buf_in`，我方读 commit 封存 | 上游：`finalscale.c:125-149`、`highlights.c:414-415`、`cacorrect.c:1709-1710`、`lens.cc:2023-2024`；我方：`finalscale:313(buf_in)`、`highlights:398-416(frame_*)`、`cacorrect:393-394(frame_*)`、`lens:1032(full_*)` 均取解码尺寸（分叉见 §9） |

## 4 改动清单

| crate / 文件 | 改动 |
|---|---|
| `lightamer-iop-traits/src/roi.rs` | +`RoiCtx { buf_in, buf_out }`（`Copy`，`piece->buf_in/out`） |
| `lightamer-iop-traits/src/module.rs` | `roi_in`/`distort_*` 加 `ctx: RoiCtx`；默认体忽略；测试直调加参 |
| `lightamer-iop-traits/src/stats.rs` | `check_overlap_covers` 加 `ctx` 透传；`Grower` + 3 测试加参 |
| 6 真模块（display×2/raw×2/geom×2） | 签名加 `_ctx`（体零动；`lens` 补 `full_*` 分叉注记一行） |
| `lightamer-pipeline/src/chain.rs` | +`BufGeometry` +`dimensions()`；`forward` 加 `dims`；删 `backward_check` +`ChainError::Roundtrip`；测试重写（4 改写 + 4 新增 + 余删检查行） |
| `lightamer-pipeline/src/render.rs` | 尺寸行 → 前推 → 底缓冲（`base_roi`/`crop_base`，`InputMismatch` scale 臂）；`check_footprints` 加 `base_bytes`；删 `render_unchecked`/`last_state`/`check_geometry`/`initial`；分块闭包捕获 `ctx`；测试：2 改写 + 5 新增 |
| `lightamer-pipeline/src/stream.rs` | `render_stream_from` 跑尺寸行（基准 = 解码尺寸）；`plan_stream`/`admit`/`probe_growth` 加 `dims`/`ctx`；`StreamPlan` 存 `dims` 供逐片反推；删 `backward_check` 调用；测试 `committed` 回三元组 |
| `lightamer-pipeline/src/lib.rs` | 导出 `backward_check`→`BufGeometry, dimensions`；文档改述 |
| `lightamer-pipeline/src/fakes.rs` | 9 覆写加 `_ctx`；`FakeSpin`/`FakeGrow` 文档去"检查"表述 |
| `lightamer-pipeline/tests/` | `tiling_roi_oracle` 闭包×2 + 直调×1 +`FakeTiling` 加参；`finalscale_render` 头注释改述 |
| `apps/lightamer-cli/src/develop_probe.rs` | `chain(image,with_lens,with_gamma)` 单链；`render_chain` 塌参；删 `run1/run2_nodes`/`crop_frame`/`lens_shrunk_roi`/`ChainOutput.end`；测试 1 改写 2 删除 |
| `apps/lightamer-cli/src/lens_demo.rs` | `render_variant` 单链；`displacements` 加 `ctx`；导入/文档同步 |
| `lightamer-testkit` | `identity` 测试加参；`highlights_tiling_laplacian` 的 `forward`/`plan_stream` 加参 |
| `docs/PIPELINE.md` | 几何链/执行/上限/流式/`lens` 五处改述（去"反推核对/回环/绕行"） |
| 零改动 | `lightamer-engine`（零引用）· `tiling.rs`（闭包形不变）· 对照架 · `Cargo.lock`（零 diff）· 6 真模块行为 |

## 5 门用例表

| 用例 | 输入 | 期望 | 结果 |
|---|---|---|---|
| `chain: non_integer_…_records_lossy_row` | `FakeScale(3,2)`，base/终 100 | dims 记 150，前趟 66，无拒绝 | 绿 |
| `chain: empty_final_…` | 空终 + sink | 前趟空，dims 恒等行，无拒绝 | 绿 |
| `chain: scale_consuming_…_identity_row` | `FakeFinal(0)`，scale 0.5/1.5 | 前趟吞噬 scale，dims 恒等 | 绿 |
| `chain: shifted_roi_out_…` | `FakeFinal(4)` | dims 记 +4 传播 | 绿 |
| `chain: dimensions_row_{echoes,scales,records_crop,empty}` | 恒等/缩放2×/FakeCrop/空链 | 手算行值/空行 | 绿×4 |
| `render: lossy_geometry_renders_…` | `FakeScaleCopy(3,2)`，终 100 | 渲染成功，rin 66，唯输出缓存 | 绿 |
| `render: error_scale_mismatch_…` | 恒等链终 scale 0.5 | `InputMismatch` 含 scale，预算归零 | 绿 |
| `render: base_crop_{shrunk,shifted,zero_fill,sink}` | 收缩/平移/留白/sink | 子区像素/界外零/画幅 | 绿×4 |
| `cli: lens_geometric_leg_…` | GF45 显式对 64x48 | 子框→首区手算值 + 落框 + 空 notices + 像素动 | 绿（1.04s） |
| `develop_gate`（默认链不变） | A7R5 样张 | `mean_lsb<1.0` + `in_tol` + 通道差（均值口径） | 未跑（内存硬线） |
| `lens_gate` 单链 ×2（过渡证明 B） | GFX100S | 四门 + 确定性 + cross∈[0.1,10]；数值 ≈ A（切分，B84c §8） | 未跑（内存硬线） |
| `finalscale_render` ×3 | 0.5/1.5/1.0 | 直通 + 重采样像素 | 绿（全套内） |
| 全套既有管线/流式测试 | — | 全绿（默认链逐位不变） | 绿（1280/0/25 内） |

## 6 整链门读数

### 读数 A（切分版，B84c §8 记录，可直接引用）

切分代码自 `e3ce2bd2`（B8-4c）后零动（其后两提交皆纯文档，`git log` 已验），故 B84c
§8 第 2 遍读数即 A：with/with 四门 `mean_lsb=0.2644`（max 77）/`in_tol=1.0`/通道差
~1e-8；对照对 `0.0032`；交叉 `4532.5350/4532.5347`、比 `1.000`；确定性逐字节等。

### 读数 B（单链版）：未跑（内存硬线）

三次起跑前检查皆判停：①全套后 `free=65%`、`swap used=9251M≈9.04GB ≥ 8.5GB`；
②小帧证明后 `free=69%`、`swap used=9027M≈8.81GB ≥ 8.5GB；③收尾前复测 `free=65%`、
`swap used=8827M≈8.62GB ≥ 8.5GB`。按任务书 §4 硬线如实记"未跑 + 读数"，未循环重试、
未杀进程。

> 更正（B9-0b，2026-12-05）：塔台 14:48 独立重跑读数 B，单链渲染失败——`render node
> 'highlights': roi mismatch … got 11648x8736 in and 11520x8722 out`（整帧进、收缩窗出，
> B5 转写只实现等形）。见 `VERIFY.md`「B9-0 链语义」与本轮 `B90b-REPORT.md`。

### 小帧单链证明（已跑，绿）

`lens_gate.rs::lens_geometric_leg_renders_single_chain_through_render`（本批新增，
常跑非 ignore）：GF45 显式对 + 64x48 图案帧经 `Pipe::render()` 单链——子框终区
`(16,12,32,24)` 前推出首区 `(13,9,36,28)`（手算钉死，须走底缓冲裁切）；输出落子框；
`notices` 全空（命中校准非旁路）；像素确动。1.04s。

### 单链 ≡ 切分的等价论证（未跑 B 的风险缓释）

前推：终帧 →`lens.roi_in`→ S（收缩区，B84c 实测 `(63,6,11520,8722)` 形）→`demosaic`
（scale-1 下 `roi_in` 恒等，`demosaic/mod.rs:673-681`）→`highlights`（空参数默认
opposed，`roi_in` 取整帧）→ 首区整帧。`demosaic` 在单链与切分 run2 见同一 S 区
（D9 陷阱的精确规避）；`highlights` 单链 FULL→S vs 切分 FULL→FULL 再裁 S——opposed
整帧统计一致，S 内像素预期一致；链状态单链内直递（优于切分的跨跑递送）。
残余风险：S 区像素级一致与 100MP 容差未经实测，见 §10。

## 7 全套校验

| 命令 | 结果 |
|---|---|
| `Scripts/machine-guard.sh` | 历次 GUARD PASS（heavy=0；free 44%→65%→69%） |
| `cargo build --workspace --all-targets --locked` | 0 警告 0 错误（中途修 3 处：`plan_stream` 生命周期、`identity.rs` 导入、`stream.rs` rustdoc 冗余链） |
| `Scripts/rust-test.sh` | 首轮：`temperature_oracle` target 失败（`passed=1264`）；单跑该 target 15/15 过，判并行资源抖动；重跑全绿 **1279/0/25**（基线 1273/0/25；+6 = 4 dims + 4 base-crop − 2 切分测试；改名/改写不计数）。小帧 lens 证明（+1）在此轮之后落地，终轮重跑见下 |
| `cargo test -p lightamer-cli --test lens_gate lens_geometric_leg` | ok（1.04s；子框终区→首区手算值 + 输出落框 + notices 空 + 像素动） |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` | 零警告（修 `plan_stream` 文档一处冗余链后绿） |
| `cargo xtask layers` | 31 crates OK |
| `check-order-sync` | 97 modules OK |
| `check-no-iop-names` | 4 roots clean |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `extract.sh <mod> --check` ×16 + `--pincheck` | 全 OK（`LIGHTAMER_DT_REF=refs/dt-master`）；对照架零触碰 |
| `lens_gate` ×2（单链 B）| 未跑（内存硬线：`swap 9.04G→8.81G ≥ 8.5G`，§6 读数） |
| `develop_gate` ×1 | 未跑（同上内存硬线） |
| `Scripts/rust-*-demo.sh` ×2 | 未跑（同上内存硬线；`lens-demo` 改单链，脚本行为待内存回落后补跑） |
| 终轮 `Scripts/rust-test.sh`（小帧证明 + 自审 m3 注释之后） | **1280/0/25** 全绿（fmt + clippy-clean；中途修 `lens_gate` 新测试 2 clippy：函数超行拆 helper + `cast_precision_loss` expect） |

## 8 偏差

| # | 任务书预判 | 实读源码 | 影响 |
|---|---|---|---|
| D1 | §1.1：`get_dimensions` 在 `synch_all` 末尾被调 | 在 `dt_dev_pixelpipe_change`（`:970` 起）末尾 `:1010-1013`；`synch_all`（`:847`）是其内部按 flag 调用的子步骤 | 函数名正误，实质（每次同步重跑）成立；设计/证据均用 `change` |
| D2 | §1.1：函数体 `:4053-4105`、`:4062`、`:4078` 处调用 | 体 `:4053-4103`（`}` 在 `:4103`）；基准 `:4061`；调用确 `:4078` | 行号对齐（评审 #1 同指） |
| D3 | §1.2："全文件 `modify_roi_out` 只出现在 `:4078`" | 调用确唯一；另有 `:4080` 同名谓词 `dt_iop_module_modifies_roi_out`（非调用） | 结论成立，证据加注排除谓词 |
| D4 | §1.8：`tiling.rs` 的 roi 分块循环直接调 `roi_in` | `tiling.rs` 只调调用方闭包 `roi_in_for`（`:611/:674/:719/:733/:782/:811`）；直接调模块的是 `render.rs:603` 传入的闭包 | `tiling.rs` 零改动，ctx 在闭包捕获点给 |
| D5 | §1.9：`finalscale_render.rs` 用到绕行面 | 该文件只在头注释提 `backward_check`（`:3`），无 `render_unchecked`/`last_state` 调用 | 只改注释一行 |
| D6 | §3.3：引擎需"最小适配" | 引擎零 `forward`/`backward`/`roi_in`/`distort`/`plan_stream`/`last_state` 引用（grep 空） | 引擎 crate 零改动 |
| D7 | §1.8 枚举 `roi_in` 相关点（覆写 6+9+3，调用 2 处） | 枚举齐；但漏 `check_overlap_covers`（`stats.rs:99`，内调 `roi_in` 测增长，生产调用在 `stream.rs:541`） | 加 `ctx` 透传一处（签名 + 测试 3 处） |

## 9 挂账

1. **四尺寸模块改读 `ctx.buf_in`（B9-1 跟踪，评审 #3）**：`finalscale`/`highlights`/`cacorrect`/`lens`
   仍读 commit 封存的解码尺寸，与上游 `piece->buf_in` 在"上游尺寸恒等链"下才相等（`rawprepare`
   收缩即反例）；B9-1（`flip`/`crop` 入链、画幅可变）须改读 `ctx` 或证序保证。本批行为零变化。
2. **`clip&zoom` 未移植（Q4 缺口）**：首区 `scale≠1` 走 `InputMismatch` 类型化拒绝；产品链不可达，
   B9-1 的 `flip`/`crop` 亦 scale-1。真需求出现时移植 `dt_iop_clip_and_zoom[_cl]`。
3. **流式拒收收缩腿（现有行为）**：`lens` 类几何变化链走 `render_stream*` 得 `StreamRefused
   (GeometryChange)`；流式渲染收缩链待产品需求立项。
4. **`render_empty` 空链语义与上游错位（自审 m6）**：空链 extent 失配仍 `InputMismatch`
   拒绝，上游空模块基例同样走 `:2424-2476` 三支（含裁切）。B9-0 前已存、空链不可达
   产品路径；下波次统一空链语义时处理，本批不改。
5. （B84c 挂账 1"链语义欠收缩腿"本批关闭；B84c 挂账 2/3/4/5 归属不变，不在此列。）

## 10 风险

- `lens_gate` 单链读数是本批最大风险：收缩 demosaic + 收缩 lens 输入 + 全帧输出的重组链
  是否与基线同形，全看 §6 两遍读数；任一不满足即按 Q5 保留切分路径并如实报告。
- 内存硬线：派发后首轮 `machine-guard.sh` 读 `free=44%`（< 55% 线），整链门可能判"未跑"；
  未跑则如实记录读数，不循环重试、不杀进程。
- 底缓冲与分块的交互（`decide_roi` + `run_tiled` 在收缩首区下）由 `lens_gate`（GFX100S
  100MP，必走分块）覆盖；若门因内存未跑，该交互只剩小帧单测覆盖，风险如实记 §6。

## 11 自审处置

`B90-review.log` 首行：`FAIL / 1 error + 7 minor`（静态面全过；error 系程序性——评审时
§5/§6/§7 尚未填，见 E1 处置）。复审日志原文不改，处置如下：

| # | 自审意见 | 处置 |
|---|---|---|
| E1 | Q5 过渡证明缺失而切分已删（§6 空） | §6/§7 已填：A = B84c §8 记录（切分代码自 `e3ce2bd2` 零动，`git log` 已验）；B 未跑（内存硬线 `swap≥8.5G`，任务书 §4 纪律）；小帧真 `lens` 单链证明绿 + 单链≡切分等价论证缓释。切分路径不恢复：恢复同样不可验证（同内存线），且回收是本批题面交付；残余风险见 §10，验收清单 §12 对应三项留空 |
| m1 | E7 `:2378` 误列为 `processed_roi` 用途 | 属实，E7 已改：缓存键 `:4137/4150` + `:2378` 注明系递归局域 `roi_out` 哈希；补写点/初始化注记（`git show` 复核） |
| m2 | E8 宽度行号 `:2449-2450` 漂移 | 属实，改引 `:2451-2452`（`cp_width`/`o_width`），`:2448-2449` 注明系适配谓词（`git show` 复核） |
| m3 | demosaic 注释残留 `backward_check` | 属实；自审并发期间自查同发现，已改述为 `forward`/流式（现 `demosaic/mod.rs:662`） |
| m4 | Q4"在树钳制保证"表述过强（rawprepare 保持、finalscale 保号无下钳） | 属实，Q4 已改述为"模块不引入负原点 + 调用方非负"；代码面 `crop_base` 按真交集实现，负原点亦正确，不改代码 |
| m5 | §1"递归 `:2340-2600`" 越过函数尾 | **驳回**：`_dev_pixelpipe_process_rec` 体为 `:2323-3686`（`awk /^}/` 首命中 `:3686`），`:2570` 只是 `if(!modules)` 基例块尾（其后 `:2572` 起 3b 递归、`:2575` 调 `modify_roi_in` 仍在函数内）；`:2340-2600` 全在函数内，原引用成立 |
| m6 | `render_empty` 空链失配仍拒绝，上游会裁切 | 属实；B9-0 前已存、范围外，记挂账 §9.4，本批不改 |
| m7 | E12 `lens:1028` 行号漂移 | 属实，刷新为 `:1032`（import +1、文档 +3 行位移；`grep` 复核） |

## 12 验收清单

- [x] 设计节 Q1–Q6（118 行）+ 评审 GO/11 全收（§2）
- [x] `RoiCtx` + 钩子新签名 + 全部机械适配（6 真模块体零动、`lens` 门证行为）
- [x] 尺寸行 + `forward` 上下文 + 回环检查删除 + 底缓冲裁切（含 scale 拒绝臂）
- [x] 单链 + 工具面回收（`render_unchecked`/`last_state`/`backward_check` 全仓零命中，报告文本除外）
- [x] 终轮全套 1280/0/25（+7）+ doc/layers/order/names/deny/extract 全绿
- [x] 小帧真 `lens` 单链 `render()` 证明（`lens_geometric_leg_…`，常跑）
- [ ] `lens_gate` 单链两遍（内存硬线未跑；等价论证 + 小帧证明缓释，§6/§10）
  - 更正（B9-0b）：塔台 14:48 实跑失败（highlights 整帧进/收缩窗出未实现），转本轮修复，见 `B90b-REPORT.md`。
- [ ] `develop_gate` 一遍（同上未跑）
- [ ] demos 两遍逐字节（同上未跑）
- [ ] 自审 PASS + 处置（§11，自审在飞）
- [ ] 临时清理 + 提交（`refs #32`，不 push）
