# B14-1c-d 蒙版演示 — 执行报告

**看图**：仓库里 13 张对照条在 `.work/gsd/phases/rust-core/waves/b14-evidence/mask_compare_*.png`，每张从左到右三格 =「前（无模块）| 后（+1 EV + 该蒙版）| 该帧自己的蒙版平面」；形状看 `circle/gradient/ellipse/path`，算子看 `op-*`，组设置看 `group-invert`（外亮内暗）与 `group-opacity`（内 0.6 灰）。整幅 16 位帧与整幅蒙版平面只活在脚本临时目录（本次未给保留目录，见 §1 第 8 条）。所有数字对照见 §3，图上「对不对」只由这些数字支撑。

## 0 摘要

- **时间盒**：开工 `14:18:39`，最终提交 `15:28` 前后（墙钟 ≈70 分钟，≤120）；其中设计评审 17.5 分钟（`14:23:47`–`14:41:20`）、自审 19 分钟（`14:58:54`–`15:17:51`）、演示两次各 ≈2.7–2.9 分钟。
- **提交**：`fc8a3c99`（`mask-demo` 子命令 + 自洽检查 + 8 个单元测试 + 接线 + README 一行）、`2bdbcc46`（`Scripts/rust-b14-mask-demo.sh`）、本报告与证据图（末提交）。均 `refs #32`，未 push。
- **脚本运行**：**2 次**（首跑一次通过；自审 6 条 minor 处置脚本尾后留证重跑一次；§0.6 上限 3 次）。第 1 次 `14:55:35`–`14:58:29`（174.5 s，含 release 构建；峰值 RSS 3,590,635,520 B ≈ 3.34 GiB；起跑空闲 53%），第 2 次 `15:21:35`–`15:24:17`（161.9 s；峰值 3,467,411,456 B ≈ 3.23 GiB；起跑空闲 50%）；两次均 exit 0、均含 `mask-demo: all 13 masked frames consistent`，`machine-guard.sh` 均通过。
- 基线读数（开工时实测）：`CI=1 cargo test -p lightamer-cli --lib --bins --locked` = lib **112** 通过 / bins **15** 通过；收工 = lib **120** / bins **15**（+8 = 任务书列的 7 条 + 评审追加的 1 条）。
- 门未动：`crates/**`、`apps/lightamer-cli/tests/**`、`Cargo.toml`/`Cargo.lock` 零 diff；`--test mask_gate` 仍 2 通过 / 13 ignored。

## 1 偏差

1. **任务书「第一次带 `--evidence`」与检查 3「对照图也比」自相矛盾**：按检查 3 执行，两次运行各带 `--evidence` 到各自目录，13 张对照条也逐张 `cmp`；只把 run1 的拷进 `b14-evidence/`。设计评审 issue 11 同判。
2. **削顶跳过收窄**（设计评审 issue 1）：`E` 任一通道 == 65535 的像素**只跳过第 3 类**（between）；`m == 1`/`m == 0` 是 `a·0+b·1` / `a·1+b·0` 的逐位恒等，与削顶无关，仍逐字节检查。任务书 §2.2 的「跳过」按此读法执行。
3. **追加「忽略蒙版」探针**（设计评审 issue 2）：partial 像素在平面预测该侧至少移动 16 LSB 时，必须离该侧参考 ≥2 LSB（`ENDPOINT_SPREAD/ENDPOINT_MARGIN`）——否则 `F == E`（蒙版没接上）也能通过 between。两个方向对称，削顶像素不参与。
4. **单元测试 8 条**（任务书列 7 条）：多出 `ignored_mask_is_caught`，是第 3 条偏差的正对照。
5. **控制点以未裁剪归一分数存**、运行时用解码元数据换算像素（设计评审 issue 8）：缺省样本上换算结果恰为任务书的 `(2820,1879)`、`(2265,1879)`、`(288,192)`、`(5500,3700)` 等；换样本时同一点仍落在同一归一位置。
6. **蒙版平面文件名保留整段帧名**：`mask_shape_circle_mask.png`（任务书 `mask_<same>_mask` 的字面读法；设计评审 issue 6）。
7. **梯度端值量化期望**（设计评审 issue 3）：顶 `0.999906`、底 `4.9e-5`（同一 S 形两端，非恰 1/0；任务书正文的「≈0.999 / ≈0.001」按此细化）。
8. **保留目录未行使**：本次运行未给第二个参数（脚本会拷 15 帧 + 13 平面，GB 级）；脚本该分支存在但未实测，记 §6。
9. **基线读数**：任务书说 CLI 单元测试数塔台未量——已按 §0 开工时量 112+15，收工 120+15。
10. **脚本两次运行**：第 1 次 `14:55:35`–`14:58:29`（174.5 s，峰值 RSS 3,590,635,520 B ≈ 3.34 GiB，起跑空闲 53%）；自审 6 条 minor 处置后第 2 次 `15:21:35`–`15:24:17`（161.9 s，峰值 3,467,411,456 B ≈ 3.23 GiB，起跑空闲 50%）。两次都 exit 0、都含 `mask-demo: all 13 masked frames consistent`。第 2 次验的是改动后的脚本尾（真清理断言）与 8 GB 磁盘门。

## 2 设计

- **帧（15）**：`mask_original`（无模块）· `mask_exposure`（+1 EV，`exposure` 100% 混合、无蒙版）· 4 形状（circle / gradient / ellipse / path）· 7 算子（maximum / screen / minimum / product / sum / difference / exclusion）· 2 组设置（maximum + 输出反转；maximum + 组不透明度 0.6）。全部经 `develop_probe::run`，链 = rawprepare → temperature → highlights → demosaic → exposure → colorin → colorout。
- **蒙版平面（13）**：每帧一张整幅 8 位灰度 `mask_<stem>_mask.png`，值 `round(m·255)`；本演示自己光栅化：`RoiGeometry { x:0, y:0, width:5760, height:3840, scale:1.0, image_width:5920, image_height:3950 }`、坐标架 `CropSpace::new(140, 96)`（与 `crates/lightamer-pipeline/src/render.rs:1165-1213` 同取法）、`lightamer_blend::mask::rasterize`。
- **自洽检查**（纯函数 `check_consistency`）：逐像素 `m==1 → F==E`、`m==0 → F==O`（逐字节）；其余像素每通道 `F ∈ [min(O,E), max(O,E)] ±8/65535`，并在预测移动 ≥16 LSB 的一侧离参考 ≥2（忽略蒙版探针）；`E` 削顶像素只跳过 between 类。返回 full/clear/partial/skipped/max_excess，违例报首个像素坐标与三类计数。
- **控制点**：形状 = 内 `(0.5,0.5)` + 外 `(0.072297,0.072911)` + 外 `(0.952703,0.961013)`；梯度 = 顶 `(0.5,0.024304)` / 轴心 `(0.5,0.5)` / 底 `(0.5,0.996203)`；算子组 = only-A `(0.40625,0.5)` / A∩B `(0.5,0.5)` / outside `(0.072297,0.072911)`（均未裁剪归一，像素由元数据换算）。
- **对照条（13）**：三格横排 RGB8，每格 384×256（整数因子 15 的盒式）、整张 1152×256（≤1200）；左 = 原图缩略、中 = 蒙版帧缩略、右 = 蒙版平面灰度缩略。
- **夹具**：全部抄 `mask_gate.rs`（circle `:465`、gradient `:498`、ellipse `:904` 的 equidistant 行、path `:1261`、算子 `:1512/:1527/:1539/:1721`）；成员不透明度 1、不反转；算子组 A = circle 先、B = ellipse 后。

## 3 读数

**解码**：`decoded 5760x3840 uncropped 5920x3950 crop left=140 top=96`。

**每帧**（8 位亮度均值、对原图平均绝对差）：

| 帧 | mean | mad_vs_original |
|---|---|---|
| mask_original | 78.76 | 0.000 |
| mask_exposure | 109.66 | 30.902 |
| mask_shape_circle | 84.09 | 5.329 |
| mask_shape_gradient | 93.33 | 14.573 |
| mask_shape_ellipse | 83.58 | 4.814 |
| mask_shape_path | 81.54 | 2.778 |
| mask_op_maximum | 80.83 | 2.072 |
| mask_op_screen | 80.84 | 2.076 |
| mask_op_minimum | 78.98 | 0.222 |
| mask_op_product | 78.98 | 0.217 |
| mask_op_sum | 80.84 | 2.079 |
| mask_op_difference | 79.85 | 1.084 |
| mask_op_exclusion | 80.64 | 1.874 |
| mask_group_invert | 107.66 | 28.895 |
| mask_group_opacity | 80.09 | 1.333 |

**控制点 × 期望**（读数 = 蒙版平面 f32 原值；期望 = 任务书 §1 算子表与形状定义）：

| 变体 | 点 | 读数 | 期望 |
|---|---|---|---|
| shape_circle | inside / outside / outside2 | 1.000000 / 0.000000 / 0.000000 | 1 / 0 / 0 |
| shape_gradient | top / pivot / bottom | 0.999906 / 0.500000 / 0.000049 | ≈0.999906 / 0.5 / ≈4.9e-5 |
| shape_ellipse | inside / outside / outside2 | 1.000000 / 0.000000 / 0.000000 | 1 / 0 / 0 |
| shape_path | inside / outside / outside2 | 1.000000 / 0.000000 / 0.000000 | 1 / 0 / 0 |
| op_maximum | only-A / A+B / outside | 1.000000 / 1.000000 / 0.000000 | 1 / 1 / 0 |
| op_screen | only-A / A+B / outside | 1.000000 / 1.000000 / 0.000000 | 1 / 1 / 0 |
| op_minimum | only-A / A+B / outside | 0.000000 / 1.000000 / 0.000000 | 0 / 1 / 0 |
| op_product | only-A / A+B / outside | 0.000000 / 1.000000 / 0.000000 | 0 / 1 / 0 |
| op_sum | only-A / A+B / outside | 1.000000 / 1.000000 / 0.000000 | 1 / 1 / 0 |
| op_difference | only-A / A+B / outside | 1.000000 / 0.000000 / 0.000000 | 1 / 0 / 0 |
| op_exclusion | only-A / A+B / outside | 1.000000 / 0.000000 / 0.000000 | 1 / 0 / 0 |
| group_invert | only-A / A+B / outside | 0.000000 / 0.000000 / 1.000000 | 0 / 0 / 1 |
| group_opacity | only-A / A+B / outside | 0.600000 / 0.600000 / 0.000000 | 0.6 / 0.6 / 0 |

13 个变体 × 3 点全部与期望逐格一致。

**平面端点计数与自洽读数**（`ones/zeros` = 平面恰 1/恰 0 的像素数；一致性三类 = 该帧帧像素的类别）：

| 变体 | ones | zeros | full | clear | partial | skipped | max_excess |
|---|---|---|---|---|---|---|---|
| shape_circle | 3,051,493 | 17,692,491 | 3,051,493 | 17,692,491 | 1,347,644 | 26,772 | 1 |
| shape_gradient | 0 | 0 | 0 | 0 | 21,449,698 | 668,702 | 0 |
| shape_ellipse | 2,635,361 | 18,158,411 | 2,635,361 | 18,158,411 | 1,288,092 | 36,536 | 1 |
| shape_path | 1,644,927 | 20,090,195 | 1,644,927 | 20,090,195 | 366,615 | 16,663 | 0 |
| op_maximum | 1,095,189 | 20,247,619 | 1,095,189 | 20,247,619 | 742,768 | 32,824 | 1 |
| op_screen | 1,053,704 | 20,247,619 | 1,053,704 | 20,247,619 | 784,253 | 32,824 | 1 |
| op_minimum | 70,989 | 21,779,163 | 70,989 | 21,779,163 | 268,248 | 0 | 1 |
| op_product | 70,989 | 21,779,163 | 70,989 | 21,779,163 | 268,248 | 0 | 1 |
| op_sum | 1,109,256 | 20,247,619 | 1,109,256 | 20,247,619 | 728,701 | 32,824 | 1 |
| op_difference | 510,780 | 21,022,047 | 510,780 | 21,022,047 | 585,573 | 0 | 1 |
| op_exclusion | 810,671 | 20,318,608 | 810,671 | 20,318,608 | 956,297 | 32,824 | 1 |
| group_invert | 20,247,868 | 1,095,189 | 20,247,868 | 1,095,189 | 742,519 | 32,824 | 0 |
| group_opacity | 0 | 20,247,619 | 0 | 20,247,619 | 1,787,572 | 83,209 | 1 |

- full + clear + partial + skipped = 22,118,400（5760×3840）逐帧成立；端点计数与 full/clear 逐值相等（平面恰 1/0 ⇒ 帧类别 1/2，无第三态）。
- `max_excess` ≤ 1（容差 8）：量化误差量级，between 类无越界。
- 梯度帧全 partial（S 形两端 0.999906/4.9e-5，平面无恰 1/0），其严格探针靠 A∩B/轴心等中段像素生效；`ignored_mask_is_caught` 单测是它的正对照。
- 末行 `mask-demo: all 13 masked frames consistent` 在日志中；脚本 grep 命中。

**两次运行逐帧相同**：脚本对 15 帧 + 13 平面 + 13 对照条逐张 `cmp` 通过（日志「frames, planes and strips identical」）。
**证据预算**：13 张对照条合计 2020 KB（≤5120 KB），每张 1152×256。

## 4 评审

- **设计评审**（`.work/gsd/phases/rust-core/waves/B141CD-design-review.log`）：首行 `GO`，`12 issue`。处置：issue 1（削顶跳过收窄到第 3 类）→ 采纳；2（忽略蒙版探针）→ 采纳（对称端点距 + 16 LSB 门）；3（梯度端值）→ 采纳（期望改 0.999906/4.9e-5）；4/5（类型与私有 helper）→ 采纳（`i32::try_from`、复制 quant8/thumbnail/write helper，blend_demo.rs 零改动）；6（平面命名）→ 采纳保留整段帧名；7（成员次序）→ 明写 A=circle → B=ellipse；8（控制点样本相关）→ 采纳归一分数 + 运行时换算；9（文件数恰好）→ 采纳（28 张显式清单 + 计数断言）；10（磁盘峰值门）→ 采纳（起跑查 TMPDIR 卷，后按自审 minor 抬到 ≥8 GB）；11（两次 `--evidence`）→ 采纳并登记 §1 第 1 条；12（逐帧控制点）→ 采纳（形状三点、算子组三点）。
- **自审**（`.work/gsd/phases/rust-core/waves/B141CD-review.log`）：首两行 `PASS` / `0 error + 6 minor`。6 条 minor 的处置：
  1. 脚本「卫生」步是空检查（`ls -d "$TMP"` 在 trap 前必然成功）→ 已改为显式 `rm -rf` + `[ ! -e ]` 断言，第 2 次运行实测 `tmp removed`。
  2. `mask_gate.rs` 行号引用漂移 → 已改 `:1205`/`:1157`/`:1175`（circle/gradient/ellipse/blob/operator 的引用实读无误）。
  3. 本报告占位（`15:1x`、`~x 分钟`、§4 补记）→ 本次编辑填实。
  4. `MaskReport.masks` 注释写「file stem」实际推 `.png` 文件名 → 已改「file name」。
  5. `render_probe` 透传 `develop-probe:` 错误前缀 → 保留：与 `blend_demo` 同形态（错误在人读文案里已带帧上下文），不为前缀统一改动两条演示的错误面。
  6. 临时盘 4 GB 门低于峰值估计 → 已抬到 8 GB；未提前释放 run1 整幅帧（两次运行各自独立输出是 cmp 的前提，8 GB 门已覆盖峰值）。

## 5 技能偏差

- `rust-best-practices` 的「一个测试一个断言」不跟（本仓既有测试是多断言；`running_clipped`/`partial_tolerance` 一个测试内分段断言更能表达同一契约）。`thiserror`/`anyhow` 不引（本仓手写 `util::Error`）。
- `ponytail` 的「复用既有」与范围红线冲突：`blend_demo` 的 `quant8`/`thumbnail_rgb8`/`write_rgb8_png` 是私有且该文件不许动，故在 `mask_demo.rs` 复制同形 helper（注释写明来源与理由），未改其可见性。
- `ohmyrust` 只取 `references/agent-pitfalls.md` 与 `references/idiomatic-and-lints.md` 的避坑准则；按任务书不跑其子命令（`audit`/`gate` 等）。
- 无 `unsafe`；所有 `#[expect]` 带理由注释；公开项（`MaskRequest`/`MaskReport`/`run` 及字段）有文档注释。

## 6 遗留

- **parametric 一格未做**：任务书基线行明确「本批不做」——它的蒙版平面需要模块输入/输出两张 Lab 引导图，公开接口造不出。
- **脚本「保留目录」分支未实测**（本次未传第二参数）；逻辑 = 拷 `run1/*.png` 后清 TMP，失败文案与其他分支同形。
- 演示的严格端点探针只在 `mask_demo.rs` 内；`mask_gate.rs` 的整链门未改（本批红线）。
- 全套测试未跑（塔台跑）；本批只跑受影响的 `--lib --bins`（120+15）、`--test mask_gate`（2+13 ignored）、fmt、workspace clippy、rustdoc 门。
- 对照条已进 `.work/gsd/phases/rust-core/waves/b14-evidence/`（13 张，2020 KB）；整幅帧与整幅平面未入库（脚本临时目录已清）。
