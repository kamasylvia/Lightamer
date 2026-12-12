# B14-3a-1 报告（画出来的蒙版穿过几何模块）

## 0 摘要

- 时间盒：开工 2026-12-12 20:38，收工见文末；上限 170 分钟。
- 提交（五个，均未 push）：
  - `1753dc76 feat(blend): batch mask point transforms per rasterized array` —— `MaskSpace` 批量方法 + 七处调用点 + 三条 blend 侧测试。
  - `7f5a263d feat(pipeline): carry drawn masks through the module transform chain` —— `ChainSpace`、接线、撤两道守卫、单元/集成/分块测试。
  - `af6e3ed3 test(pipeline): pin mask cache keys and the downstream-only rekey` —— 管线键负测 + 渲染级命中测试 + `docs/PIPELINE.md` 坐标变换段。
  - `268bfc8a fix(pipeline): address the first self-review round` —— flip 对照判别力、own-record 单测不可交换化、false 语义文档、删除 dead `with_distort`。
  - `0ca5505e docs(blend): tighten the drawn-mask transform docs for round two` —— 上游行号、BACK_INCL 含自身、false 语义收窄、PIPELINE 枚举、奇尾截断单测。
- 读数：
  - `CI=1 cargo test -p lightamer-blend --lib --locked`：**64 passed / 0 failed**（整 crate，轻，整跑）。
  - `lightamer-pipeline` 按名过滤：`chain` 39 passed；`apply_blend` 4 passed；`tiled_blend` + `chain_space` 8 passed；`mask_key*` + `mask_edit_rekeys` 3 passed。
  - **整 crate `cargo test -p lightamer-pipeline --lib` 跑了两次**：21:20 第一次读线关着（load 2.25、free+inactive+speculative ≈ 4.79 GiB < 6 GiB、内存空闲 59%），只跑按名过滤；21:55 线开（`vm.loadavg` 3.36 < 5、free+inactive+speculative ≈ 6.05 GiB ≥ 6 GiB、`memory_pressure` 空闲 72%），整跑 **192 passed / 0 failed / 4 ignored**（20.3 s）；两轮修复后最终整跑 **193 passed / 0 failed / 4 ignored**（19.1 s，新增 odd-tail 单测）。
  - 规格级逐位门：`mask_oracle` **35 passed**、`path_oracle` **20 passed**（全绿；批量调用没改数值）。
  - 新集成文件 `mask_transform.rs`：**3 passed**。
  - 每提交前门：`cargo fmt --all --check`、clippy（`-p lightamer-blend -p lightamer-pipeline`，参数逐字沿用 `Scripts/rust-test.sh`）、`RUSTDOCFLAGS="-D warnings" cargo doc -p … --no-deps`、`cargo xtask check-no-iop-names`（`OK (97 names, 4 roots clean)`）全绿。
  - 全套 `CI=1 Scripts/rust-test.sh` **未跑**（重活；线关着，读数同上）。设计评审与自审实例各跑了一次（见 §4）。

## 1 偏差（源码/任务书不符处，实读为准）

- 任务书 §2.1 测试第 2 条要求「逐点方法改成 `panic!`」。本仓 clippy 以 `-D clippy::panic` 扫全部 target（含测试），`panic!`/`unreachable!` 都不许。改成计数空间：逐点方法把 `point_calls` 加一，断言它为 0；回归信号等价（哪个调用点改回逐点，计数立刻非零）。
- 任务书 §2.2 的缩放门写 `geo.input.scale`；实现同时查 `geo.input.scale` 与 `geo.output.scale`（`RoiGeometry` 用的是 `geo.output`，设计评审 minor #9）。行为上两边在现行管线恒等，拒绝文案两者都报。
- 任务书 §2.2 的 crop 端到端示例写「取左上四分之一」。设计评审必修 #1：裁剪原点为 0 时 `crop` 的 `distort_backtransform` 早退不动点，这一对与恒等对照都没有判别力。夹具改为 64×48 上 `cx=cy=0.25, cw=ch=0.75`（偏移 (16,12)，四对齐），比较 R0 的对应窗口。
- 任务书给的部分行号是派单时读数：`apply_blend` 的整幅门在树上位于 `render.rs:1148-1160`（不是 1142-1160）；`mask.rs` 七处调用点行号在批量改写前为 1241/1301/1365/1512/1566 与 `path.rs:1425/1431`，与任务书 §1.2 一致。`chain.rs` 行号因删代码整体前移。
- 任务书 §2.5「四块都提交之后」——文档段并入第三提交（与测试同批），没有单独第四个提交。
- `crates/lightamer-blend/src/lib.rs` 未动（无需再导出）；`crates/lightamer-pipeline/src/fakes.rs` 只改了 `with_distort` 的过期注释（设计评审收口清单 #10）。

## 2 设计

- **`MaskSpace` 批量方法**（`lightamer-blend`）：`input_to_roi_points` / `roi_to_input_points`，输入是平铺 xy 对，缺省实现逐点调原方法（`IdentitySpace`、`CropSpace`、`Box<dyn MaskSpace>` 零改动）。`as_chunks_mut::<2>()` 只处理完整的对，奇数尾值不动。七处调用点（圆轮廓/网格、渐变网格、椭圆轮廓/网格、路径 `points`/`border`）都改成「先把未变换坐标写进数组，每个数组一次批量」；浮点表达式与点序一个字符没改。
- **`ChainSpace<'a>`**（`lightamer-pipeline/src/chain.rs`）：持 `&[CommittedNode]`（链头到带蒙版节点，含）、同前缀 `&[BufGeometry]`、`CropSpace`。
  - `roi_to_input`＝`dt_dev_distort_backtransform_plus`：逆链序对每节点调一次 `distort_backtransform`，`RoiCtx = RoiCtx::new(to_wire(buf_in), to_wire(buf_out))` 取**该节点自己的**尺寸行记录；返回值不看；最后 `CropSpace::roi_to_input_points`（装载器裁剪在最外层）。
  - `input_to_roi`＝`dt_dev_distort_transform_plus`：先 `CropSpace::input_to_roi_points`，再正链序 `distort_transform`，返回值同样不看。
  - 两个批量方法先把数组截到偶前缀（`split_at_mut(len & !1)`）：`crop`/`flip`/`lens` 收到奇数长度会整体返回 `false` 且一点不动，截断保证「完整对都变换、落单值不动」。
  - 逐点方法只把点装进 2 长栈数组后调批量，不另写第二条路。
  - `new` 对 chain/dims 长度做 `debug_assert_eq!`；文档写明尺寸行 x/y 是输入相对簿记值、不读作偏移，区域偏移不重复加（`forward` 已归零）。
- **接线**（`render.rs`）：主循环缓存 peek 之后，只有「节点未命中 + `blend.mask` 带画出来的成员」才在栈上构造 `ChainSpace`（前缀 `split_at(index+1)`，裁剪从 `req.image.raw` 取，无 RAW 为 (0,0)），以 `&dyn MaskSpace` 传给 `run_untiled` / `run_tiled` → `apply_blend`；其余情况传 `&IdentitySpace`（ZST，不分配）。缓存命中路径不构造。
- **撤守卫**：删 `ChainError::MaskGeometry`（变体/Display/文档/记账）、`mask_probe_ctx`、`transforms_points`；`has_drawn_members` 留下并改文档（它是「建不建链」的判据）。`apply_blend` 删整幅门与自造 `CropSpace`/`IdentitySpace` 段，`RoiGeometry` 仍取 `geo.output`；保留一条类型化拒绝：画出来的蒙版落在 `geo.input` 或 `geo.output` 的 scale ≠ 1 区域（文案写「管线没有缩放渲染路径，蒙版坐标是全分辨率输入像素」）。面检查（输入/输出面 extent 与行距相等）照旧。
- **既有测试改写**：`a_drawn_mask_behind_a_distorting_module_is_refused` → `drawn_masks_build_behind_and_on_distorting_modules`（三条链都 `Ok`）；`a_parametric_only_mask_is_exempt_from_the_geometry_gates` 与三个辅助函数删除（门没了）；`apply_blend_refuses_a_mask_off_the_identity_geometry` → `apply_blend_refuses_a_drawn_mask_on_a_scaled_region`（scale 0.5 → `RenderError::Frame` + 偏移区域照常渲染）；`apply_blend_exempts_a_parametric_only_mask_from_the_geometry_gate` → `apply_blend_parametric_members_ignore_geometry_and_mix_with_drawn_ones`（前半保留，末尾改为混入画出来的成员后照常渲染，并用圆心处的 alpha=1 钉住）。两条只改签名的调用点同步。

## 3 读数

新测试（名称 → 断言要点）：

- `lightamer-blend`（3 条）：
  - `batch_matches_pointwise_bitwise`：`CropSpace` 一批含负数、非整数、>2^16 的点，两个方向的批量结果与逐点 `to_bits` 全等。
  - `batch_leaves_a_trailing_odd_value_alone`：奇数长度最后一个值不动。
  - `every_shape_batches_its_point_arrays_once`：计数空间 + 逐点计数为 0；圆 2 次、渐变 1 次、椭圆 2 次、路径 2 次（`points` + `border`）。
- `lightamer-pipeline` 单元（6 条新增/改写）：
  - `drawn_masks_build_behind_and_on_distorting_modules`（改写）：三条链 `build_chain` 都 `Ok`。
  - `chain_space_backtransform_walks_the_chain_in_reverse`：A(back x·2)、B(back x+3) 的链上 `roi_to_input` = `(x+3)·2`（不是 `x·2+3`），`input_to_roi` 是其逆，往返逐位。
  - `chain_space_ignores_each_hook_result`：移点但返回 `false` 照样移；返回 `false` 且不动 = 恒等。
  - `chain_space_hands_each_node_its_own_row_record`：链 [narrow(100), wide(400)] 的 back 得 500，证明每节点读自己的记录（共享记录会得 200/800）。
  - `chain_space_adds_the_loader_crop_outside_the_chain`：back 在链变换之后加裁剪、forward 在链变换之前减。
  - `chain_space_batch_matches_pointwise_bitwise`：含负数与非整数，两个方向 `to_bits` 全等。
- 渲染级（2 条新增）：
  - `tiled_blend_behind_a_crop_matches_untiled_bitwise`：真 `crop` 在前 + 蒙版 `TiledGain`（factor 8），预算 100_000 逼出分块（trace 断言的 masked 节点 `process_calls > 1`），分块与不分块输出逐位相同。
  - `mask_edit_rekeys_the_masked_node_and_downstream_only`：链 [a, b(圆), c, d]，改半径后 b/c/d 未命中、a 命中（`probe.calls()` 1/2/2/2），改回后四个全命中且输出与第一次逐位相同。
- 缓存键（1 条新增）：`mask_key_tracks_paths_members_groups_and_parametric_channels`：路径节点坐标、路径控制点、成员 opacity、组算子、组输出反转、组不透明度、parametric 通道参数七类各改一处 → 带蒙版节点与下游键变、上游键逐位不变；改回键逐位还原。成员 invert 已由 `mask_key_tracks_every_shape_field` 覆盖，不重复。
- 集成 `crates/lightamer-pipeline/tests/mask_transform.rs`（3 条）：
  - `chain_space_arithmetic_through_flip_and_crop`：真 `flip`(FLIP_X) + `crop`(0.25/0.25/0.5/0.5) 链的 `roi_to_input([x,y]) = [48-x, y+12]`（手算），往返逐位。
  - `drawn_mask_tracks_a_crop`：R0（不裁剪）对 R1（crop 在前）的对应窗口最大绝对差 **逐位 0**（任务书下限 1e-5，断言写成 bitwise 0）；恒等空间对照实测 **3422.25**（断言 ≥0.05）。
  - `drawn_mask_follows_a_flip`：R1 与「R0 镜像 + 测试自建 `MirrorX` 空间的蒙版重放」逐位相同；恒等对照实测差 2750.25（断言 ≥0.05），把 `ChainSpace` 改成恒等后该测试 FAILED（第一轮自审抓出的无判别力问题已修）。
- 反向对照（每处改 → 跑一条 → 看红 → `git checkout --` → `git status` 确认还原；全在干净提交点之后做）：
  1. `ChainSpace::roi_to_input_points` 逆链序改成正链序 → `chain_space_backtransform_walks_the_chain_in_reverse` FAILED。
  2. 删掉 `self.crop.roi_to_input_points(points)` → `chain_space_adds_the_loader_crop_outside_the_chain` FAILED。
  3. 圆网格改回逐点 → `every_shape_batches_its_point_arrays_once` FAILED（逐点计数非 0）。
  4. 端到端内建对照：恒等空间那一格实测差 3422.25（≫0.05），对照有判别力。另做一条额外对照：把 `ChainSpace` 两个批量方法改成直接返回（恒等链）→ `drawn_mask_tracks_a_crop` FAILED，证明这一对看得见接错的链。
- 规格级门：`mask_oracle` 35 / `path_oracle` 20 全绿（批量改写前后都跑过）。

## 4 评审

- 设计评审（`.work/gsd/phases/rust-core/waves/B143A1-design-review.log`）：**NO-GO** → 处置后开工。
  - 重点 (a)：`RoiCtx` 取该节点自己的记录（结论对）；crop 之后下游 `geo` 原点为 0，偏移只能由 crop 自己的 backtransform 加回（结论对，不重复加）。
  - 重点 (b)：分块与不分块一致（结论对：两条路都在拼装后整幅调一次 `apply_blend`，`ChainSpace` 不读 per-tile 几何）。
  - 必修 #1：端到端 crop 夹具原点必须非零且 4 对齐（已改，见 §1）；顺带订正 scale 1 的蒙版网格是 4 不是 16。
  - 必修 #2：补三条 blend 侧测试（已补）。
  - 次要 #6–#11：偶前缀截断、`apply_blend` 改必选 `&dyn MaskSpace`、`ChainSpace::new` 长度 `debug_assert`、缩放门查 `geo.output`、文档收口清单（PIPELINE.md / mask.rs 模块文档 / fakes 注释 / trait 文档 / lib.rs 导出 / ChainSpace x/y 说明）、exposure 测试固定 manual —— 全部照做。
- 自审第一轮（`.work/gsd/phases/rust-core/waves/B143A1-review.log`）：**FAIL / 1 error + 4 minor**，全部处置（新提交 `fix(pipeline): address the first self-review round`）：
  - error：`drawn_mask_follows_a_flip` 的圆在镜轴上（center x = WIDTH/2），蒙版平面镜像对称，恒等空间与正确链逐位相同——测试无判别力。已改圆心 `[0.3, 0.5]`（离轴）并补恒等空间对照（断言差 ≥0.05）；反向验证：把 `ChainSpace` 批量方法改成恒等 → 该测试现在 FAILED（改前仍绿）。
  - minor #2：own-record 单测用的是同一种加宽假模块（可交换）且记录 buf_in==buf_out。已换成一个读 `buf_in` 加宽、一个读 `buf_out` 缩放的不可交换组合 + `buf_in/buf_out` 不同的记录；期望值 5x+100（错配读法会得 303/104/205）。
  - minor #3：文档把「返回 false」的例子写成零裁剪 `crop`（实际它返回 `true` 且不动点）。`ChainSpace` 与 `docs/PIPELINE.md` 已改为「false = 奇数点 / 外来 commit / lens 建不起 modifier；零裁剪 crop 返回 true 不动点」。
  - minor #4：`FakeScale::with_distort` 是旧几何门的死替身（唯一调用者已改写）。字段/方法/调用点已删，接受测试改用真移点的 `FakeHook`。
  - minor #5：§2.3 提交把文档段一起带上（任务书要求一块一提交）。已在 §1 记录原因：文档段依赖最终语义，且路径在允许清单内；没有重写历史。
- 自审第二轮（`.work/gsd/phases/rust-core/waves/B143A1-review-2.log`）：**PASS / 0 error + 5 minor**，逐条核对第一轮四条均已落实；5 条 minor 全部处置（新提交 `docs(blend): tighten the drawn-mask transform docs for round two`）：圆轮廓/网格上游行号（1229-1231 / 1305-1307）、trait 文档 BACK_INCL 含自身（`develop.c:3151-3221`）、false 语义收窄（lens 可能写回已处理点再返回 false）、PIPELINE 的输出 ROI（`roi_out`）与缓存键枚举、`ChainSpace` 奇尾截断单测（`chain_space_odd_tail_stays_untouched`）。

## 5 技能偏差

- `ohmyrust`：只取知识与只读扫描（未跑 `init`/`clean`/`gate`，未装任何工具）。
- `rust-best-practices`：本仓口径优先——公开项写文档注释、错误类型手写、不跟「一个测试一个断言」。
- `ponytail`：最小完整改动；未加新依赖、未加抽象层；`ChainSpace` 只暴露 `new` 与 trait 方法。

## 6 遗留

收工 2026-12-12 22:55（用时约 137 分钟）；两轮自审日志是正本（`B143A1-review.log` FAIL/1 error+4 minor，`B143A1-review-2.log` PASS/0 error+5 minor），全部处置后树干净。

- 22 MP 整链门（flip / crop / ashift / lens 四道）、分块差图三数、缓存命中演示的读数归 **B14-3a-2**（要本机资源线）。
- 流式遇混合的处置归 **B14-3b**（`stream.rs` 本批未动）。
- `ashift` 与 `lens` 的开校正整链没有小图集成对（需要标定数据与样张），归 22 MP 门。
- 全套 `CI=1 Scripts/rust-test.sh` 未跑（线关着的读数见 §0）；塔台在资源线开时补跑。
