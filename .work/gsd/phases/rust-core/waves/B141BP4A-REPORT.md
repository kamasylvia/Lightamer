# B141BP4A-REPORT:把 path 蒙版接进画出来的蒙版模型

执行 lane B14-1b′-4a。任务：`Shape` 进 `Path` 变体 + `rasterize` 接线 + CLI `--mask-path` + 成对 sin/cos 判定。下一条 lane（-4b）做 XMP 写出、22 MP 门与演示，不在本 lane。

## 0 摘要

- 时间盒：2026-12-10 13:50 派出；设计评审约 5 分钟；实现与门约 40 分钟；自审约 7 分钟；自审 minors 修约 15 分钟；退出全套约 13 分钟。共约 68 分钟，150 分钟盒内收口。
- 提交（6 块，逐块先红后绿，**本 lane 提交未 push**）：
  - `19b1603b` test(blend,pipeline): pin the five-member pre-path snapshot（§2.1 钉子）
  - `80920607` feat(blend,cli): wire the path shape into the drawn mask model（§2.2 模型 + CLI 测试匹配修正）
  - `9d726919` test(pipeline): gate path members through MaskSpec against the oracle（§2.3 七门）
  - `a937d43e` feat(cli): add --mask-path to develop-probe（§2.4）
  - `8f6fb2af` fix(blend): fuse the rotation pairs the TU contracts into sincosf（§2.5，两对）
  - `cf873fbf` fix(review): pin the negative feather and harden the mask flag match（自审 3 minor）
- 全套（`CI=1 Scripts/rust-test.sh`，退出前）：**1557 通过 / 0 失败 / 61 忽略**（fmt + workspace clippy + oracle-symbols 全过；基线 1543，+14 = 本 lane 新门）。

## 1 偏差（源码与任务书不符处，以实读为准）

1. JSON 钉子位置：任务书 §2.1 写“`mask.rs` 底部的测试模块里加 JSON 钉子”，实际落在 `crates/lightamer-pipeline/tests/mask_oracle.rs`（`five_member_json_spelling_is_pinned`）。理由：`lightamer-blend` 无 `serde_json` 依赖（dev 也无），`Cargo.toml`/`Cargo.lock` 冻结不可加；pipeline 已有 `serde_json`。哈希钉子仍在 `mask.rs`（`five_member_snapshot_hash_is_pinned`），两钉成员值逐字相同。
2. `Copy` 去除范围：任务书 §2.2 写“`Shape` 与 `MaskShapeSettings` 去掉 `Copy`（其余派生保留）”，执行时第一版把三个内层形状（Circle/Gradient/Ellipse）的 `Copy` 也去掉了，导致 `mask_oracle.rs` 既有 12 处编译错（shape 值先移入 `Shape::` 又被 oracle 探针借用）。按任务书字面回退：只去 `Shape` + `MaskShapeSettings`，内层三形状恢复 `Copy`——`mask_oracle.rs` 既有行零改动（“只许追加”守住）。
3. CLI 测试匹配修提前：`main.rs` 两处 `match member.shape` 穷举在 §2.2 去 Copy 后即编译失败（借用后移出 + 缺 `Path` 臂），不能等到 §2.4。§2.2 提交里一并改为 `match &member.shape` + `Path => "path"` 臂；§2.4 只加新测试。
4. `path.rs` 文档注记过时：`path.rs:17-18`“no pipeline code calls `path_mask_roi` yet”现已不真，但 §0.4 冻结 `path.rs`（除两处 `sincos_f32` 改 `pub(crate)`），未改。留待后续 lane 顺手更新。
5. hash 折叠序文档：设计评审建议“先节点数、再逐节点 [8 浮点 + state] 交错”；实现为“全部浮点（`for_each_float` 序）→ 节点数 u64 → 逐节点 state u32”，文档（`hash64` 注释）按实现钉死。旧成员字节流两种写法都一样（path 是新变体），不影响兼容结论。
6. 负 border 上游行号：设计评审称“`masks.c 2507-2521` 在快照未定位”。实读：sanity 在 `src/develop/masks/masks.c:2508-2522`（path 分支），`src/develop/masks.h` 才是头文件——评审找的是不存在的 `src/develop/masks.c` 路径。代码注释与本报告引用已用实测路径。
7. XMP 子要求删除：设计评审 error 处置——`cmd_emit_xmp`（`main.rs:338-379`）首行 `check_only(["--image", "--exposure-ev", "--flip-x", "--output"])` 把一切 mask 旗标挡在外面，不存在 mask 进 XMP 的命令路径； bespoke 报错属 ponytail 该砍。结论记为“无此路径”，无代码。

## 2 设计

### 2.1 哈希字节流

每成员：tag u8（circle 0 / gradient 1 / ellipse 2 / path 3）→ opacity 位 → invert 字节 → `for_each_float` 序浮点位 → 变体尾旗（gradient `linear`、ellipse `proportional`）。path 在浮点后追加：节点数 u64 小端 → 逐节点 state u32 小端（节点序）。旧成员字节流与 §2.1 钉子逐位一致（`five_member_snapshot_hash_is_pinned` 绿；旧快照 `0xa3bc…/0x8bc6…` 在钉内复用）。

`for_each_float` 的 path 臂顺序：`corner` x,y → `ctrl1` x,y → `ctrl2` x,y → `border` x,y（文档注明顺序即哈希的一部分，与 `masks.h:266-274` 字段序一致）。

### 2.2 `validate` 判定与上游行号

- 空节点表 → `MaskInvalid`：上游 `_path_get_mask_roi`（`src/develop/masks/path.c:5467`）在 `points_count <= 2`（空表连 `3*nb` 控制头都没有）返回 0、缓冲不动；circle/ellipse“没有轮廓可走”同规则。
- 非有限值 → `for_each_float` 覆盖（含 opacity 门）。
- 负 `border` → **接受**（B141BP4A 临时探针，`git checkout` 已还原）：C 侧 `p1[4..]` 等段数组第 5 元为 `cw * border * min(wd, ht)`（`path.c:1605-1629`，`point1->border[1]` / `point2->border[0/1]` / `point3->border[0]` 四处），数学对半径线性，负值镜像羽化而非未定义；12 组对照（smooth/quad × scale 1.0/0.5 × identity/crop + 边跨窗复测）`path_mask_roi` 与 `probe_mask_path_roi` 逐位等、零 panic。GUI 通道把 feather 钳在 [0.0005, 1.0]（`path.c` FEATHER 臂），负值 UI 不可达、只经手写输入进入；C 有定义 + Rust 逐位复现 → 接受。上游 load-time 只修首节点非有限 border（`src/develop/masks/masks.c:2508-2522`），符号不管。
- `state` 不校验：渲染器从不读（`path.rs:70-71`）；`NORMAL=1/USER=2`（`masks.h:173-174`）。

### 2.3 `extent = None` 依据

设计评审修正原任务书“group.c 三处传 NULL”（实为 1099 条件 `use_extent ? &extent : NULL`、1245/1361 无条件 NULL）：行为正确的理由是**本仓 `rasterize` 契约**——预清零整平面（`mask.rs` `out.fill(0.0)`）+ 全平面最大值折叠（`fold_into` 整面取 max），恰为 NULL-extent 语义；`roi_half_prefill_no_extent_matches_oracle` 把它钉死。返回值丢弃的依赖：`NotEnoughPoints` 只在空表出现，已被 `validate` 前置拦（`rasterize` 先调 `validate`；空 shapes 也先拒）。注释已改引此依据。

### 2.4 `Copy` 调用点清单

- 去 `Copy`：`Shape`、`MaskShapeSettings`。保留 `Copy`：`CircleShape`、`GradientShape`、`EllipseShape`（§1.2）。
- 改借用/补臂（§2.2 提交）：`main.rs` 两测试 `match member.shape` → `match &member.shape` + `Shape::Path(_) => "path"`。
- 其余经 `cargo check --workspace --all-targets` 全绿验证零遗漏：`mask.rs` 内全 `&member.shape`/`&shape` 借用；tests 内 `if let … = &mut m.shapes[0].shape` 走 match ergonomics 无移动；engine/history/pipeline/develop_probe/mask_gate 全是新建值移动构造；`Some(spec.clone())` 系显式 Clone 不受影响；无结构体在二者上透传 `#[derive(Copy)]`（`MaskSpec` 本就非 `Copy`）。
- `mask.rs` tests 内 `vec![*member]` → `vec![member.clone()]`（§2.1 钉内；去 Copy 后 `clone_on_copy` 不再触发）。

## 3 门清单

### 3.1 新测试钉什么

- `five_member_json_spelling_is_pinned`（mask_oracle）：五成员完整 JSON 字符串逐字等 + 反序列化回等。成员：circle(0.2/0.05)；线性 gradient（opacity 0.5）；S 形 gradient（invert）；等距 ellipse；比例 ellipse（opacity 0.75/invert）。
- `five_member_snapshot_hash_is_pinned`（mask 单元）：整规格 `0xafff_9d54_06d1_bfa8` + 五单成员 `0xa3bc…/0x2f47…/0x0305…/0x8bc6…/0x52c1…`（前二/四与旧快照同值）。
- `path_member_hash_pins_nodes_and_states`（mask 单元）：path 单成员 `0x4750_bf9f_2954_d8dc` + feather 改/ state 改/ 顺序反三臂 `assert_ne`。
- `path_validate_covers_empty_nonfinite_and_signed_feather`（mask 单元）：空表拒 / NaN 拒 / 负 border 接受 / state=999 接受 / opacity 门仍拦。
- §2.3 七门（mask_oracle，全 `to_bits` + 非平凡 + 正对照）：
  1. `path_inside_fills_the_whole_roi`（整幅 1.0 分支；全 ones 断言）
  2. `path_edge_crossing_matches_oracle`（smooth-per-node-feather / polygon / 自交三角；skip 区先断言 `INVALID_COORDINATE` 样本再比；羽化带 + 移窗对照）
  3. `path_feather_only_matches_oracle`（全 <1、部分 >0）
  4. `path_scaled_offset_matches_oracle`（scale 0.5/0.25）
  5. `path_crop_matches_oracle_and_differs_from_uncropped`（140/96；裁剪输出与未裁剪对照必须不同）
  6. `path_full_frame_matches_oracle`（不裁剪 + 裁剪各一；88 MB/缓冲，唯二全幅；无羽化臂改断言为“有 1 有 0”）
  7. `path_fold_matches_group_expressions`（path+circle 复用 `fold`；path 全落在 ROI 外 + circle 一节）
- `path_mask_parses_nodes_and_keeps_flag_order`（CLI）：四旗标混排保序；短写（ctrl=corner、border=0、state=1）与 8 浮点全写字段断言；9 个用法错（3/5/7 域、非数字×2、空串、尾随 `;`、lone `;`、空中间节点）。
- `fused_sincos_matches_oracle_bitwise`（§2.5）：ellipse rot 7° + gradient rot -141.5°，逐位。

### 3.2 改坏自查表（每次改完 `git checkout --` 还原，提交前树干净）

| # | 改坏 | 结果 |
|---|---|---|
| ① | §2.3 裁剪门 `&crop_space` → `&IdentitySpace` | `path_crop…` 红（`assert_bits_eq` 首错即停）——裁剪对照有效 |
| ② | `rasterize_shape` 的 path 臂 `None` → `Some(&mut extent)` | 7 门**全绿**——零预填下 extent-box 清零是 no-op，符合预期（“看情况”成立） |
| ③ | edge 门 ours 侧节点裸反转（不用 oracle 侧） | `path_edge…` 红（smooth 臂羽化带断言先红：反转后带移出窗口）——门对顺序敏感 |
| ④ | `hash64` 去掉 state 折叠 | `path_member_hash_pins…` 红——state 臂有效 |
| §2.5 | 先写 fused 门再换实现 | 换前红（ellipse pixel 1173 差 1 ulp：ours `0x3f7f3798` vs oracle `0x3f7f3797`；gradient pixel 0 差 1 ulp），换后绿——记录见 §3.3 |

### 3.3 §2.5 逐处判定与正对照读数

上游 C 相邻同参确认（钉版 `0217b5f1d5` 实读）：
1. circle 轮廓 `mask.rs:669-670` ↔ `circle.c:1203-1204`（`cosf` 先，`total * cosf(phi)` / `total * sinf(phi)` 相邻）
2. gradient 旋转 `mask.rs:813-815` ↔ `gradient.c:1298-1299`（`sinf` 先，`sinv`/`cosv` 相邻；GUI 侧 `:669-670` cos 先是另一调用点，无关）
3. ellipse 轮廓 alpha `mask.rs:928-929` ↔ `ellipse.c:1819-1820`（cos 先）
4. ellipse 轮廓循环 `mask.rs:943-944` ↔ `ellipse.c:1853-1854`（cos 先）
5. ellipse 反解 alpha `mask.rs:1015-1017` ↔ `ellipse.c:1487-1488`（cos 先）

归档证据：`target/debug/build/lightamer-oracle/58fa815e97ae21e7/out/1d1ea73a2512983e-mask_tu.o` 经 `nm -u` 引用 `___sincosf_stret`（`ls` 定位，未 `find target/`）。

绑定序核对（`sincos_f32` 返回 `(sin, cos)`，`path.rs:514/521`）：gradient 取 `(sinv, cosv)`；ellipse fill 取 `(sin_alpha, cos_alpha)`——错序编译不报错，逐处已对。

临时搜索探针读数（不提交，测完 `git checkout` 还原；`--nocapture` 原文）：
- circle：半径 0.05..0.35（600 点，`circpts` 恒 360 单网格）+ 半径 0.002..0.02（90 点，`circpts` 176..360 真变网格），窗 straddling rim——**0 命中**。结论：不换。
- ellipse：rotation 0..90° 步 0.25°（半径 [0.3,0.2]，窗 1200×800）——命中 7°/13°/15.5°（取首三即停）。
- gradient：rotation -180..180° 步 0.5°——命中 -141.5°/-140.5°/-111.5°。
- 隔离：只换 fill 对后 ellipse 臂即绿（gradient 臂仍红，pixel 0 差 1 ulp）→ ellipse 命中责任方 = fill 对（`ellipse.c:1487-1488`）；轮廓两对无独立阳性，按“找不到不换”保留分离调用。

宿主门：变化只在 macos/aarch64（本机 darwin/arm64，`__sincosf_stret`）；其余宿主回落分离调用即无-op。换后：§2.3 七门 + `path_oracle` 20 门 + blend 27 门全绿（见全套）。

提交类型 `fix`（可观测 1-ulp 行为修正）。

## 4 评审（待自审结论填）

- 设计评审：`B141BP4A-design-review.log` 首行 NO-GO，3 error + 7 minor；处置：
  - E1 CLI 两匹配缺 Path 臂 → §2.2 已补 `Shape::Path(_) => "path"` 两处。
  - E2 提交态测试缺口（hash pin / validate 臂 / MaskSpec 直通门）→ 已补（§3.1）。
  - E3 负 border “跑通≠一致” → 改判据为 oracle 位等（12 组），`masks.c` 行号实为 `masks/masks.c:2508-2522`（评审查错路径）。
  - M4 XMP bespoke 报错 → 删，要求不成立（§1.7）。
  - M5 extent 依据 → 改引 rasterize 预清零+全面 fold + `roi_half_prefill_no_extent_matches_oracle`。
  - M6/M7/M8/M9/D10 → 哈希序文档化、Copy 清单锁死、sincos 绑定序+宿主门+证据原文、解析细节钉死（`;` 切、`,` 切、仅 2/8 域、不 trim）。
- 自审：`B141BP4A-review.log` 首行 `PASS / 0 error + 3 minor`（评审实例自写；只读评审，`--skip path_full_frame` 跳全幅，fused 红侧因禁 mutation 未独立复现）：
  - minor-1 负 border 无树内门 → 已补 `path_negative_border_matches_oracle`（自审后提交；负羽化在网格坍成硬阶跃，非平凡断言取“有 1 有 0”，位等仍是 oracle）。
  - minor-2 `mask_opt` 通配臂 → 显式 `--mask-path` 臂 + `_` 落 `Failure::Usage("unknown mask flag")`（自审后提交）。
  - minor-3 fused 红侧两像素只记在我方报告 → 已把 ellipse pixel 1173（`0x3f7f3798` vs `0x3f7f3797`）与 gradient pixel 0（`0x3e7547b7` vs `0x3e7547ab`）写进门注释（自审后提交）。
  - 第二轮评审未派（0 error，按任务书只有 error 才重审）；停在干净提交点。

## 5 技能偏差

- ohmyrust `audit`（分发器，`crates/lightamer-blend`）：`score 90, 0 error / 2 warnings`，皆 `RAW_BOOL_PARAM`（`fold_shape`/`fold_into` 的 `invert: bool`）。不改：fold 签名镜像上游 `_fold_first_maximum`/`dt_masks_combine_maximum` 表达式，且改签名会 churn 既有调用；仅参考。
- ohmyrust `init --apply`/`clean --apply`/`gate` 未跑；无新依赖、无 lint/格式化配置改动（除 `cargo fmt` 对新行的常规排版）。
- rust-best-practices：`thiserror` 不引（手写 `BlendError`，本仓口径）；`#[expect]` 压 lint 维持本仓惯例（`reason` 写法按既有文件体例）；测试非“一个断言一个测试”（本仓门风格：非平凡+正对照多断言同门，M2-8/2-9 体例）。
- ponytail：XMP bespoke 报错砍掉（§1.7）；sincos 只换两对（§3.3）；path.rs 文档旧注记未动（§1.4）；全幅门卡二（§3.1-6）。

## 6 遗留

- `path.rs:17-18` 旧注记（§1.4）留给后续 lane。
- circle/ellipse 轮廓三对分离调用保留（§3.3）：若将来某配置翻出 1-ulp，门会红，届时再换。
- 22 MP `#[ignore]` 门、XMP 写出、演示：下一条 lane（-4b）。
- 跳过/未验：`cargo deny` 未单独重跑（零依赖变化，基线 yanked 0 条复用；全套脚本内无 deny 门）；22 MP `#[ignore]` 门按纪律未跑。
