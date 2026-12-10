# B141BP4B-REPORT: path 蒙版的 XMP 形式与整链门

## 0 摘要

- 时间盒：16:03 派出 → 16:39 报告定稿，用 36 分钟（≤ 150 分钟）。
- 提交 2 个（均未 push，`refs #32` 尾注）：
  - `741a435b` feat(cli): XMP path 蒙版形式（§2.1）。
  - `abb1de4c` test(cli): path 整链门（§2.2，顺带含 xmp.rs 单测体内 4 行 clippy 修）。
- 两道重门各一次过（`path_matches_baseline` 跑 2 次：第 1 次 `tail -25` 截掉 blob 行，为补日志重跑 1 次，两次 beyond/encloses 读数逐值相同；引擎门跑 1 次）。
- 自审 `PASS`（0 error + 0 minor）。停在干净提交点。

## 1 偏差（任务书读数 vs 实读）

1. 塔台预检读数全部命中：`PATH = 1 << 1`（masks.h:40）、`dt_masks_point_path_t` 字段序 corner/ctrl1/ctrl2/border/state（:266-274，state 偏移 32）、`NORMAL = 1`/`USER = 2`（:171-175）、path 无旧版迁移特例、首节点羽化卫生检查在 :2507-2521。设计评审实例未核上游原文（其日志明示）；我用 refs 只读核过，与预检逐条一致。
2. `mask_nb` 现状与预检一致：组行 `1 + 成员数`，成员行恒 `1`；path 成员改为节点数，其余三形逐字节不变（g12/g13 整文档 golden 照绿）。
3. 设计评审 P0-1：任务书手写金标里 0.125/0.0625 两字写错（0.125 = `0000003e`、0.0625 = `0000803d`），已按修正值落字，并加逐字转换器双写。
4. 设计评审 P0-2：`PathPoint.state` 取 `u32`（与上游 int 同 4 字节 LE，零转换；`PathPoint` 补 `Copy`，`PathMask` 只 `Clone`）。
5. 设计评审 P1-5 顺手修：`MaskMember.shape` 字段注释 "Circle or gradient." 已过期（ellipse 落地未改），改为 "One drawn shape."。
6. clippy 新 lint：`chunks_exact(4)` 触发 `chunks_exact_to_as_chunks`（本机工具链新增），改 `as_chunks::<4>()`（同文件已有先例）；`path_variant` 参数改 `&[PathNode]`（`needless_pass_by_value`）。两处均为测试/门代码，无产品字节变化。
7. README 零改：`--mask-path NODES` 已在探针行登记（设计评审 P2-12 预判成立，已核对）。
8. 评审日志文件名大小写不统一：设计评审实例写的是 `B141BP4b-design-review.log`（小写 b），自审写的是 `B141BP4B-review.log`；均为实例所写，不改。

## 2 设计

### 2.1 36 字节布局（对 `dt_masks_point_path_t`，masks.h:266-274）

| 偏移 | 字段 | 字节 |
|---|---|---|
| 0 | corner[2] | 8 × f32 LE |
| 8 | ctrl1[2] | f32 LE |
| 16 | ctrl2[2] | f32 LE |
| 24 | border[2] | f32 LE（短边分数） |
| 32 | state | u32 LE（NORMAL 1 / USER 2，渲染面不读） |

`mask_type::PATH = 1 << 1`；`MaskShape::Path(PathMask)`，`points_le()` = 36 × n 拼接；空表 `debug_assert`（调用者保证非空，CLI 解析永不产空）。

### 2.2 `mask_nb` 与 `Copy` 调用点

- 组行仍 `1 + 成员数`；成员行 `match &member.shape { Path(p) => p.points.len(), _ => 1 }`。
- 全仓 grep `MaskShape`/`MaskMember`：xmp.rs 内部全借用（`&group.members`、`&member.shape.points_le()`、`type_bits(&self)`），mask_gate 三处构造位，main.rs/develop_probe 用的是 blend 侧类型——去掉 `Copy` 后零按值使用，无他改。

### 2.3 三夹具与分支

- `path-blob`：`smooth_loop(&loop_corners(8, 0.15))` + 全节点羽化 0.02，覆盖普通内部分支。
- `path-beyond`：`[0.6,-0.2],[1.2,-0.2],[1.2,1.2],[0.6,1.2]` sharp 节点 + 羽化 0.02，盖右侧约四成并越过右/上/下边界，覆盖裁到 ROI 分支。
- `path-encloses`：`[-0.5,-0.5],[1.5,-0.5],[1.5,1.5],[-0.5,1.5]` sharp + 羽化 0，ROI 全在 path 内，覆盖 ROI 在 path 内分支。

### 2.4 区域控制点推导

未裁剪幅 5920×3950，装载器裁剪 140/96：输出 x = 未裁剪 x × 5920 − 140，y = 未裁剪 y × 3950 − 96。中心 (0.5, 0.5) → (2820, 1879)；beyond 内 (4596, 1879) = 未裁剪 x 0.8（距左边缘 0.6 有 1184 px，羽化 0.02 × 短边 ≈ 79 px 到不了），外 (1000, 1879) = 未裁剪 x ≈ 0.19；blob 外点 (100, 100) 距斑块边缘数千像素。读的都是基线蒙面（防跨实现 2 LSB 残差让反向对照误 pass）。正对照：内 ≈ 不混合参照（≤ 2 LSB）、外 ≈ 空参照（≤ 2 LSB），反向两差值 > 100 LSB、整幅均值两边都 > 100 LSB——两边都没混合/模块都没开会被任一对照抓住。encloses：整幅对不混合参照均值 < 2.0 LSB、对空参照 > 100 LSB。

## 3 门的读数

- 起跑前：`Scripts/machine-guard.sh` 每次 `GUARD PASS`；memory_pressure 空闲：path 第 1 次 60%、引擎门起跑等 2 轮（49% → 50%）、path 第 2 次等 2 轮（49% → 52%）。
- `path_matches_baseline`（第 2 次全量，`--exact --ignored --nocapture --test-threads=1`，release）：
  - `mask-gate: path-blob best=(0,0) mean=0.002632 max=341 p99=0 p95=0 p50=0 in_tol=0.999999970 ch_delta=[2.423e-9,7.268e-9,4.157e-9]`
  - `mask-gate: path-blob opaque 0/0 crossed 3707/6641 mean 7227.781/714.058`
  - `mask-gate: path-beyond best=(0,0) mean=0.006814 max=326 p99=0 p95=0 p50=0 in_tol=0.999999729 ch_delta=[6.190e-8,3.882e-8,3.019e-8]`
  - `mask-gate: path-beyond opaque 0/0 crossed 10136/7946 mean 4241.161/3700.678`
  - `mask-gate: path-encloses best=(0,0) mean=0.002728 max=1 p99=0 p95=0 p50=0 in_tol=1.000000000 ch_delta=[3.331e-9,1.544e-8,1.033e-8]`
  - `mask-gate: path-encloses mean 0.000/7941.839`
  - `test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 9 filtered out; finished in 50.89s`
  - 第 1 次 beyond/encloses 四行与上逐值相同（blob 行被 `tail -25` 截掉，故重跑）。
- `mask_engine_path_export_matches_probe`（1 次）：
  - `mask-gate: engine == probe at 5760x3840 (path-blob)`
  - `test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 9 filtered out; finished in 7.06s`
- 非忽略套件（末次编辑后）：`cargo test -p lightamer-cli --lib` 104 通过；`--test mask_gate` 2 通过 / 8 忽略；`cargo clippy --all-targets --locked -- -D warnings` 干净；`RUSTDOCFLAGS="-D warnings" cargo doc -p lightamer-cli --no-deps --locked` 干净；`cargo fmt --check` 干净。

## 4 评审

- 设计评审（`B141BP4b-design-review.log` 首行 `GO`，12 条 issue）：P0-1/P0-2 见 §1.3/§1.4；P1-3 文档注释已补；P1-4 mask_gate 全限定路径、既有行零改动（`git diff` 确认纯追加 352 行）；P1-5 见 §1.5；P1-6 Copy 零漏改（自审复核 grep 一致）；P1-7 空表 `debug_assert` + 文档；P2-8 按 `mask_id="2"` 切片定位；P2-9 encloses 阈值点名 `mean_abs_diff`；P2-10 prefs 隔离 + 清理已补；P2-11 新字面量零 `crop` 子串（中英皆避，坐标推导见 §2.4）；P2-12 README 已核对零改。12 条全关闭。
- 自审（`B141BP4B-review.log` 首行 `PASS`，0 error + 0 minor）：独立对 refs 上游原文核了类型位/布局/state，18 字金标逐字验算，`mask_nb` 仅 path 分支变化，设计评审 12 条确认关闭；未跑测试（任务禁令），以 §3 实跑为准。

## 5 技能偏差（本仓优先）

- ohmyrust：只取知识（避坑两份 references 已读），`audit`/`gate` 等子命令本批不跑；`#[expect]` 须 reason——本 lane 无新增 allow（mask_gate 顶部既有 crate 级 allow 不动）。
- rust-best-practices：Ch.5 单断言不跟（本仓多断言钉行为；path 金标一测多断）；Ch.7 类型状态不跟；Ch.4 `thiserror` 不引（无新失败路径）；Ch.8 文档注释遵循。
- ponytail：最小改动——夹具小函数照 oracle 体例抄、引擎 JSON 照 ellipse 门同构、README 复用既有登记零新增。

## 6 遗留

- `crates/**` 逐字节未动；演示（四形状前后对比 + 经典组）在 B14-1c。
- 全套回归由塔台跑；本 lane 只跑受影响套件（§3 末）。
- 退出状态：`git status --porcelain --untracked-files=no` 空、`git diff --cached` 空；无在跑 omp 实例（两派发均已退出；`ps` 仅剩塔台 wrapper，非我派实例，未碰）；无残留测试工作目录；`/tmp/b141bp4b-*` 已清。

跳过/未验项 + 风险：重门上限内（path 2/2、引擎 1/2）故无停工项；风险是基线二进制行为——若后续基线升级改 path 光栅化，`max=341/326` 的单点门限最先报警，属预期内哨兵。
