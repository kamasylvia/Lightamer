# B14-1b′-3 — path 蒙版的 ROI 光栅化

## 1. 结论头

**PASS**。上游 `_path_get_mask_roi`（含包围盒 / 裁剪 / 羽化三件）逐行转写落地，门是整幅浮点缓冲区逐位 + extent 四整数 + 返回值的逐位相等；`CI=1 Scripts/rust-test.sh` = **1531 通过 / 0 失败 / 61 忽略**（基线 1520/0/61，本 lane +11 个新测试）；全部门与静态检查绿。产品接入（第 ④ 条）明确未做。

## 2. 设计

### 2.1 公开入口

```rust
// crates/lightamer-blend/src/mask.rs（只新增这一件，别的不动）
pub struct MaskExtent { pub x0: i32, pub y0: i32, pub x1: i32, pub y1: i32 }

// crates/lightamer-blend/src/path.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathRoiOutcome { Drawn, NotEnoughPoints }

pub fn path_mask_roi(
    nodes: &[PathNode],
    roi: &RoiGeometry,
    space: &dyn MaskSpace,
    buffer: &mut [f32],
    extent: Option<&mut MaskExtent>,
) -> Result<PathRoiOutcome, BlendError>
```

理由：

- 输入与 `rasterize_circle` 同构（`nodes` / `roi` / `space` / `buffer`），产品接入不需要第二套约定；`buffer` 长度必须是 `roi.width * roi.height`，与 `mask::rasterize` 共用 `BlendError::ShapeMismatch`，不新造错误类型。
- `extent: Option<&mut MaskExtent>` 直接映射上游的 `dt_masks_extent_t *const`。`None` 时三处 extent 写与清区都不做（上游注释：前提是缓冲区全零）；`Some` 时三处写全部转写。
- 返回值区分上游 0/1：`NotEnoughPoints` = `points_count <= 2`（缓冲区与 extent 都不动）；`Drawn` = 1。缓冲区长度不对走 `Err`，因为那是调用方违约，不是上游返回码。

**四个返回点的 extent / 缓冲区语义**（设计评审 #2、#8 的补正）：

| 返回点 | 返回值 | extent | 缓冲区 |
|---|---|---|---|
| `points_count <= 2`（`path.c:5499-5504`） | 0 | 不动 | 不动 |
| path 与 feather 都不在 ROI（`:5595-5600`） | 1 | `{0,0,0,0}` | 不动（预填保留） |
| 整幅在路径内 / 裁剪失败也算环绕（`:5660-5666`） | 1 | `{0,0,w,h}` | 整幅 `1.0`（预填不保留） |
| 其余（`:5605-5623` 的包围盒调用 + extent 清区，随后两条填充腿） | 1 | `{x0,y0,x1,y1}` | 盒内被清区/写入；盒外预填保留 |

### 2.2 四个函数的 Rust 位置（全部 `path.rs` 内，私有）

| 上游 | Rust |
|---|---|
| `_path_bounding_box_raw` (4881-4926) | `path_bounding_box_raw(...) -> (xmin, xmax, ymin, ymax)`（C 的四输出指针改返回四元组，纯函数） |
| `_path_crop_to_roi` (5273-5428) | `path_crop_to_roi(path, point_count, xmin, xmax, ymin, ymax) -> bool` + `crop_pass(...)` |
| `_path_falloff_roi` (5431-5463) | `path_falloff_roi(buffer, p0, p1, bw, bh)`（debug 断言 `buffer.len() == bw*bh`） |
| `_path_get_mask_roi` (5467-5827) | `path_get_mask_roi(...) -> PathRoiOutcome`（逐行；公开入口只做尺寸/域校验） |

`crop_pass` 是四个上游循环的共用参数化形态：差异只有三处——比较分量（`axis`）、边界值（`limit`）、`<`/`>=` 与 `>`/`<=` 的方向（`low`）。**`l`/`r` 不归 pass 所有**：上游在函数级只声明一次（`path.c:5281`），四遍共享（设计评审 #1，见 §3）。`path_crop_to_roi` 声明一次并逐遍传 `&mut`。

`clamp_c` 在 `mask.rs` 里是私有的，`path.rs` 照写一份同语义的（不为一个函数开共享模块）。

### 2.5 已登记的偏离与陷阱落点

- `vec!` 分配失败 panic 取代上游 `return 0`（不可达分支，与 B14-1b′-2 同款）。
- float→int 越界 / NaN：C 是 UB，arm64 `fcvtzs` 饱和、NaN→0；Rust `as i32` 同值，判域内不可达。
- 上游 `DT_OMP_FOR()` / `DT_OMP_FOR_CAP_THREADS()` 在 Rust 侧串行（与 circle / ellipse 先例一致）：各处只有 `MAX` 与逐行独立的填实，结果与次序无关。性能批再评估。

陷阱 / 提升点 → 落点（设计评审 #3/#4 的补全）：

| 陷阱 | 上游 | Rust |
|---|---|---|
| `FLT_MIN` 种子（= `f32::MIN_POSITIVE`） | 4892-4893 | `path_bounding_box_raw`（注释写明调用方观测不到） |
| 边界跳过区（跳转 / 到此为止） | 4891-4905、5514-5526、5576-5591 | 包围盒、移位、feather 三处 `while` / `continue` |
| 四遍串行共享 `l`/`r` | 5281、5305-5424 | `path_crop_to_roi` 声明一次 + `crop_pass(&mut l, &mut r)` |
| `delta` 除数 `(count-1)`、`count==1` 归零 | 5314-5326 | `crop_pass` 同式 |
| 找起点四边距 `+1/-1`（int→float） | 5293-5298 | 同式 |
| `(int)((float)i*lx/(float)l) + p0` 截断序 | 5451-5452 | `((i as f32 * lx) / l as f32) as i32 + p0[0]` |
| `sqrtf(int 乘加) + 1` | 5438-5439 | `((squared as f32).sqrt() + 1.0) as i32`，乘加用 `wrapping_*` |
| 三处 `MAX`（含 `buf[dx]` / `buf[dpy]` 补缝） | 5454-5461 | `max_c` + 下标 `(y+dy)*bw+x` / `y*bw+(x+dx)` |
| path 采样 int 截断 vs feather float 比较 | 5536-5547 vs 5586 | 两段循环各自照写 |
| 环绕奇偶（只看采样点） | 5548-5573（判据 `if(nb & 1)` 5568） | 同式（含 `-9999` 初值与 `width/2` 整除） |
| `ymax` 故意用 `height` | 5648-5653 | 同式（注释） |
| 边界标志 `<= 0.5` 舍入、`ystart > yend` 交换 | 5691-5700 | 同式 |
| 填实 `<= xxmax`、`v > 0.5` | 5719-5732 | 同式 |
| `p0` x 半上取整 / y 上取整（不对称） | 5764-5765 | 同式（注释） |
| `while(pf1[0]==哨兵)`、`next = p1[1]` 截断 | 5770-5782 | 同式，`p1` 保持 int |
| `extent` 的 `-3/+4` 与只清矩形 | 5612-5624 | 同式 |
| `MIN/MAX/CLAMP` 的 NaN 语义 | 宏 | `min_c` / `max_c` / `clamp_c` |

## 3. 设计评审处置

评审日志：`.work/gsd/phases/rust-core/waves/B141BP3-design-review.log`，首行 `NO-GO / 8 issue`（8 条编号，UTF-8 已核）。

| # | 结论 | 处置 | 证据 |
|---|---|---|---|
| 1 | error | **收**：`l`/`r` 改为跨四遍共享。上游 `path.c:5281` 只声明一次；某遍以 `l>=0, r<0` 结束会把这个 `l` 交给下一遍，下一遍第一个「回到界内」的点得到 `count=r-l+1<=0`，静默吞掉那次离开。首版每遍重置 = 处理了上游吞掉的离开。 | `crop_pass(..., l: &mut i32, r: &mut i32)`；`path_crop_to_roi` 声明一次并逐遍传入；`crop_pass` 文档写明该语义。155 个新增测试仍逐位绿。另做 1296 组 (夹具 × ROI) 扫描（9 夹具 × 8×6×3 ROI）未找到能触发 carry 的输入——修的是转写忠实性，不是某条已观测路径。 |
| 2 | minor | **收**：报告 §2.1 改为四个返回点 × extent/缓冲区分表（见上）。 | 本文件 §2.1 表 |
| 3 | minor | **收**：陷阱清单落点表补进 §2.5（逐条给上游行号与 Rust 落点）。 | §2.5 表 |
| 4 | minor | **收**：类型提升/截断点补进 §2.5（`MAX/MIN` 浮点比较后赋 int、`p0` 半上/上取整、`(int)ceilf` 循环初值、`px/py` 的 int→f32、`sqrtf(int 乘加)+1`）；四元组顺序在签名表里写明 `(xmin, xmax, ymin, ymax)`。 | §2.2 / §2.5 |
| 5 | minor | **收**：`path_falloff_roi` 增加 `debug_assert_eq!(buffer.len(), bw as usize * bh as usize)` 与两处补缝的等价式注释（`buf[dx]` = 同列右/左一像素，`buf[dpy]` = 下一行）。 | `path_falloff_roi` 开头与两处写 |
| 6 | minor | **收**：对照架契约补进 §4 与 oracle README——ROI 探针不能复用 `run_path` 的指针（`_path_get_mask_roi` 自己 free）；`module` 必须非 NULL；extent 由 wrapper 输出；`oracle_mask_path_pts` 的输入逐项不变。 | `path_world_init` / `run_path_roi`；§4 |
| 7 | minor | **收**：§5 用例表落地；`points_count <= 2` 的实测入口是**空节点表**（任何非空节点表至少贡献 `3*nb` 的控制头，1 节点也不可达——实测 2 节点仍 `Drawn`）。 | §5；`roi_too_few_points` |
| 8 | minor | **收**：`path_mask_roi` 文档按四分支分别陈述最小不变式（整幅填充会吃掉预填；早退一个字节不动）。 | rustdoc + §2.1 表 |

## 4. 函数名 → 实际区间 / 上游 → Rust 对照

钉版 `0217b5f1d5`，`src/develop/masks/path.c`，逐行实读核对：

| 函数 | 实际区间 | 说明 |
|---|---|---|
| `_path_bounding_box_raw` | 4881-4926 | 函数头 4881，闭合 `}` 在 4926 |
| `_path_crop_to_roi` | 5273-5428 | 函数头注释 5271-5272；闭合 `}` 在 5428 |
| `_path_falloff_roi` | 5431-5463 | 函数头注释 5430；闭合 `}` 在 5463 |
| `_path_get_mask_roi` | 5467-5827 | 函数头注释 5465-5466；闭合 `}` 在 5827 |
| `_path_get_pts_border` | 1436-1937 | 上一 lane 已转写；注释 1434-1435 |
| `_nb_wctrl_points` | 1129-1132 | 上一 lane 已转写 |

对照架片段（`upstream/`，`extract.sh mask` 逐字提取，`--check` 41/41 通过）：

| 片段 | 区间 |
|---|---|
| `mask_path_bounding_box.inc` | 4881-4926 |
| `mask_path_crop_roi.inc` | 5271-5428（含注释） |
| `mask_path_falloff_roi.inc` | 5430-5463（含注释） |
| `mask_path_get_mask_roi.inc` | 5465-5827（含注释） |

上游 → Rust（全部在 `crates/lightamer-blend/src/path.rs`）：

| 上游 | Rust |
|---|---|
| `_path_get_mask_roi` | `path_mask_roi`（公开入口）+ `path_get_mask_roi`（逐行） |
| `_path_bounding_box_raw` | `path_bounding_box_raw`（四输出指针 → 四元组） |
| `_path_crop_to_roi` | `path_crop_to_roi` + `crop_pass`（共享 `l`/`r`） |
| `_path_falloff_roi` | `path_falloff_roi` |
| `dt_masks_extent_t` | `mask::MaskExtent`（`mask.rs`，只新增这一件） |

对照架契约（设计评审 #6）：`_path_get_mask_roi` 自己调 `_path_get_pts_border` 并在每个返回点 `dt_free_align`，所以 ROI 探针不能复用 `run_path` 的输出指针；`module` 必须非 NULL（`path.c:5474` 的 `if(!module) return 0`，wrapper 给 `dev=NULL`、`iop_order=0`）。`path_world_init` / `path_world_clear` 把节点表 / GList / form / pipe / piece / module 的构造收成一处，两个探针共用；`oracle_mask_path_pts` 看到的 form/pipe 字段与改动前同值（`run_path` 现走同一构造函数，`dev=NULL`、`iop_order=0`）。ROI 探针**不 memset**（保留调用方预填），extent 恒传真实指针。

## 5. 用例表

测试文件 `crates/lightamer-pipeline/tests/path_oracle.rs`，`run_roi` 对同一预填分别跑我方与对照架，断言：返回值映射（`Drawn`↔1、`NotEnoughPoints`↔0）、extent 四整数、**整幅缓冲区逐 `to_bits`**（含 ROI 外沿与 extent 之外）。每条用例另配正对照（同夹具换 ROI，输出必变）。

| # | 夹具 | ROI（image / crop / x,y,w,h / scale） | 缓冲区 | 预填 | 空间 | 裁剪四遍改写点数（左/右/上/下） | 路由 / 读数 |
|---|---|---|---|---|---|---|---|
| 1a | F2 平滑环 | 5760×3840 / 0,0 / 0,0,5760,3840 / 1 | 88 MB | 0 | Identity | 0/0/0/0 | path+feather 都在；5,526,170 个非零 |
| 1b | F2+0.03 羽化 | 同上 | 88 MB | 0 | Identity | 0/0/0/0 | 6,547,820 个非零 |
| 2 | 大方形+0.02 | 5760×3840 / 0,0 / 100,80,2000,1500 / 0.5 | 12 MB | 0 | Identity | 0/17406/0/12605 | extent `{146,70,2000,1500}`；feather 走 `next=i-1`（i=46929） |
| 3 | F2 | 2400×1800 / 2000,1000 | 17.3 MB | 0 | Identity | 9569/4494/8082/8669 | 四遍都有活；extent 覆盖整幅 |
| 4 | F2 | 2800,1800,200,200 | 40 KB | 0 | Identity | — | 环绕 = 中间行采样扫描（path_in_roi 先 false，奇偶后 true），整幅 `1.0`，feather 不做 |
| 5 | F2 | 0,0,100,100 | 40 KB | 0.25 | Identity | — | 两 in-roi 都 false；返回 1、extent `{0,0,0,0}`、缓冲区全 0.25（一个字节没动） |
| 6 | F2+0.03 | 2700,710,400,110 | 176 KB | 0 | Identity | — | path 在外、feather 在内（`false/true`）；无 1.0，有 (0,1) 羽化值 |
| 7a | F15 三角+0.05 | 1800×1800 / 2000,1000 | 13 MB | 0 | Identity | 11376/11515/6558/5934 | 跳过区：12 次 `next=p1[1]` 跳转 |
| 7b | F16 五角星+0.01 | 同上 | 13 MB | 0 | Identity | 19476/19286/6959/3594 | 跳过区：`next=i-1`（i=66118） |
| 8a | F2 | 同 3 | 17.3 MB | 0.25 | Identity | 9569/4494/8082/8669 | extent 覆盖整幅（清区 + 写入），与对照架逐位比 |
| 8b | 大方形+0.02 | 同 2 | 12 MB | 0.25 | Identity | 0/17406/0/12605 | extent `{146,70,2000,1500}`；盒外逐字节 0.25（非空断言，至少一个盒外像素） |
| 9 | F2+0.03 | 5920×3950 / 140,96 / 2000,1000,2400,1800 / 1 | 17.3 MB | 0 | CropSpace | 12579/9368/9915/13257 | 与 identity 同 ROI 的输出必不同（space 正对照） |
| 10 | 大方形+0.02 | 同 2 | 12 MB | 0.25 | Identity | — | `extent=None`：`Some` 清成 0 的盒内像素上保持 0.25（至少一个，非空断言）；两条腿逐位比同一预填 |
| 11 | 空节点表 | 2400,1200,400,300 | 480 KB | 0.125 | Identity | — | 上游返回 0；缓冲区与 extent 都不动；`NotEnoughPoints` |

正对照（每条用例内部）：1 用 `boundary_roi()`（x=1500,y=800,500×400）与其 +40 位移；2/3/9 用本 ROI +40 位移；5 用覆盖路径的 ROI 证明「非空」；4 用 `boundary_roi` 位移（自身 ROI 在环内，位移不改变像素）。

## 6. 反向对照

做法：`/tmp` 脚本逐条把 `path.rs` 从干净副本恢复 → 只改一处（断言只匹配一次）→ `CI=1 cargo test -p lightamer-pipeline --test path_oracle --locked` → 记录失败测试名 → 从干净副本恢复。全部结束后 `cmp` 干净副本与工作文件一致、`grep -c PROBE` 为 0、`git status` 仅剩本 lane 的预期改动（提交前）；该块已单独提交，提交后 `git status` 对本 lane 路径为空。

| # | 改坏 | 结果 | 失败用例 |
|---|---|---|---|
| 1 | 包围盒 `FLT_MIN` → `f32::MIN` | **绿（预期）** | — 种子最大值在调用方始终观测不到（path+feather 至少一个在 ROI 内才读包围盒，此时盒内必有样本把 `xmax/ymax` 拉回真实值） |
| 2 | 找起点四边距去掉 | 红 | crop4 / prefilled |
| 3 | 去掉「左」遍 | 红 | crop4 / loader_crop / prefilled / skip_zones |
| 4 | 去掉「上」遍 | 绿 | — 实测不被分辨：那些被改写的点落在 ROI 底边外，`fill plain` 用未变的包围盒重刷内部，轮廓翻转被覆盖，缓冲区与 extent 逐位不变 |
| 5 | `delta` 除数 `(count-1)` → `(count+1)` | 绿 | — 差异是比例因子，尾部最大偏移 `2Δ/(count+1)`：count=9569/Δ≈1866 时 ≈0.39 px，count=4494 时 ≈0.86 px，均不足 1 px，整数截断后落在同一像素；`+500`（整像素级）改坏则红，证明该处非恒等 |
| 6 | 四遍顺序（「下」在「左」前） | 绿 | — 本用例集不分辨：这些 ROI 上四遍改写区基本不相交，角点两种顺序最终落同一像素格 |
| 7 | 去掉环绕扫描 | 红 | inside_path / outside_path（后者正对照依赖该扫描） |
| 8 | 去掉 `\|\| !crop_success` | 绿（预期） | — **结构不可达**：`path_in_roi` 为真 ⇒ `trunc(x) ≥ 2` ⇒ `x ≥ 2 ≥ 1`、`trunc(x) ≤ w-3` ⇒ `x < w-2` ⇒ `x ≤ xmax-1`；同一采样点必然满足 crop 的找起点条件，故 `crop_success` 恒真 |
| 9 | `path_in_roi` 的 `xx > 1` → `xx > 0` | 绿 | — 用例集里没有采样落在 `trunc(x) ∈ {0,1}`（即 x∈[0,2)）且其余条件成立的 ROI |
| 10 / 10b | 平移缩放 → `(x-px)*scale` | 红 | scaled_offset |
| 11 | 边界标志 `<=` → `<` | 绿 | — 只在 `xcross - floor(xcross)` 恰为 0.5 时不同；本集无恰好半像素的交叉点 |
| 12 | `xlast/ylast` 初值换第一个点 | 红 | crop4 / loader_crop / scaled_offset / prefilled / full_frame / skip_zones |
| 13 | 填实 `<= xxmax` → `< xxmax` | 绿 | — 本集这些形状的最后一列不是内部（state 在该列不置真），改后无差 |
| 14 | `v > 0.5` → `v >= 0.5` | 绿 | — 只在值恰为 0.5 时不同；填充只写 1.0 或 `1-v`（v∈{0,1}），0.5 不出现 |
| 15 / 15b / 15c / 15d | extent 边距 `-3/+4` → `0` | 红 | full_frame / scaled_offset（x1/y1 单独红 full_frame） |
| 16 | 去掉 extent 清区 | 红 | prefilled |
| 17 | `p0[1] = ceilf(y)` → `floor(y+0.5)` | 红 | 6 个用例（含 feather_only / crop4 / full_frame） |
| 18 | `op = 1 - i/l` → `1 - (i+1)/(l+1)` | 红 | 7 个用例 |
| 19 | 去掉 `buf[dx]` 补缝 | 红 | 6 个用例 |
| 20 | 去掉 `buf[dpy]` 补缝 | 红 | 7 个用例 |
| 21 | 三处 `MAX` → 直接赋值 | 红 | 7 个用例 |
| 22 | 去掉哨兵 `while` | 红 | scaled_offset / skip_zones |
| 23 | 去掉 `if(next == i) next = 0;` | 红 | skip_zones |
| 24 | 去掉「与上一段相同就跳过」 | 绿（预期） | — 同段重复画、`MAX` 幂等 |
| 25 | `sqrtf(...) + 1` 去掉 `+1` | 红 | 6 个用例 |
| 26 / 26b | `(int)(...)` 截断 → `floor` | 红 | feather_only / scaled_offset / full_frame / skip_zones / prefilled（x），另加 crop4 / loader_crop（y） |

还原核对：每轮结束 `cmp /tmp/b141bp3-path-clean.rs crates/lightamer-blend/src/path.rs` 一致；`grep -c PROBE` = 0；最终 `git status --porcelain crates/lightamer-blend/src/path.rs` 在提交前只有本 lane 的 `M`，提交后为空。

## 7. 测试数变化

| | 通过 | 失败 | 忽略 |
|---|---|---|---|
| 基线（派发时） | 1520 | 0 | 61 |
| 本 lane 后 | **1531** | 0 | 61 |

新增 11 个测试函数（全在 `path_oracle.rs`，全部非 `#[ignore]`）：`roi_full_frame_matches_oracle`、`roi_scaled_offset_matches_oracle`、`roi_crop_all_four_edges_matches_oracle`、`roi_inside_path_matches_oracle`、`roi_outside_path_leaves_the_buffer_alone`、`roi_feather_only_matches_oracle`、`roi_skip_zones_match_oracle`、`roi_prefilled_buffer_keeps_the_outside`、`roi_loader_crop_matches_oracle`、`roi_without_extent_skips_the_clear`、`roi_too_few_points`。既有 6 个测试函数行未改（`git diff <基线>..HEAD -- '*.rs' | grep -E '^-[^-].*\bfn '` 零行）。

## 8. 全套校验

| 命令 | 结果 |
|---|---|
| `Scripts/machine-guard.sh` | `GUARD PASS (heavy=0 free=57% swap=?M disk=?GB)` |
| `CI=1 cargo build --workspace --all-targets --locked` | `Finished`，输出无 `warning` / `linker` / `duplicate symbol` |
| `CI=1 Scripts/rust-test.sh` | `fmt OK` / `clippy OK` / `oracle-symbols OK`；`tests total passed=1531 failed=0 ignored=61`；整份日志 `warning` 行数 = 0 |
| `CI=1 cargo fmt --all --check` | 通过 |
| `Scripts/rust-test.sh` 内 clippy | `clippy OK`（0 warning） |
| `cargo xtask layers` | `OK: 31 crates, no layering violations.` |
| `cargo xtask check-order-sync` | `OK (97 modules, …dt-order-679d594f5d.json)` |
| `cargo xtask check-no-iop-names` | `OK (97 names, 4 roots clean)` |
| `cargo xtask check-ashift-manual` | `OK (13 manual fields, no auto-crop cells)` |
| `cargo xtask check-oracle-symbols` | `OK: 3 archives, 466 global symbols, no duplicates`（基线 465，+1 = `oracle_mask_path_roi`） |
| `CI=1 cargo deny check` | `advisories ok, bans ok, licenses ok, sources ok` |
| `Scripts/rust-budget.sh` | `overall PASS`；`target/` = 19511 MB（门 ≤20 GB）；`lightamer-iop-color` 10s（门 ≤40s，swap 读数 8020 MB 为 advisory，机器另有负载） |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` | `Finished`，0 warning |
| `LIGHTAMER_DT_REF=… tools/extract.sh mask --check` | 41/41 `OK` |
| `tools/extract.sh --pincheck` | `PINCHECK OK: all dt fragments at 0217b5f1d5` |
| `git diff <基线>..HEAD --stat` | 只有许可路径（见 §13） |
| `git diff <基线>..HEAD -- Cargo.lock` | 空 |
| `git diff <基线>..HEAD -- crates/lightamer-blend/src/mask.rs` | 只新增 `MaskExtent`（+15 行） |
| 被删函数行检查 | `git diff <基线>..HEAD -- '*.rs' \| grep -E '^-[^-].*\bfn '` = 0 行 |
| ohmyrust `audit`（只读） | `lightamer-blend` / `lightamer-oracle` / `lightamer-pipeline` 三 crate 读数（见 §9） |

## 9. 偏差

- **技能建议 vs 本仓口径**（照硬红线 1 记录）：
  - `rust-best-practices` 建议用 types/one-assertion/`thiserror`；本仓：错误类型手写 `BlendError`、不跟「一个测试一个断言」、不引依赖。
  - `ohmyrust` 的 `gate` / `init` / `clean --apply` 一律不跑；`audit` 只作读数。
- **`crop_pass` 的参数化**：上游是四段重复代码，Rust 收成一个带 `axis` / `limit` / `low` 的 pass。三处差异之外循环体逐句一致；评审 #1 后的 `l`/`r` 共享语义与上游一致。这是本 lane 唯一的结构性「改写」，理由在 §2.2。
- **`debug_assert_eq!`**：`path_falloff_roi` 增加长度断言（release 不编译）。上游靠调用方保证，Rust 侧把契约显式化。
- **`not enough points` 的入口**：文档写「空节点表」。实测 2 节点仍 `Drawn`（控制头使 `points_count ≥ 6`），与塔台读数「1 节点也可能」不一致——以源码为准：任何非空列表至少 `3*nb` 个头点。
- **`path_bounding_box_raw` 的 `FLT_MIN`**：照转（`f32::MIN_POSITIVE`），注释写明调用方观测不到。
- ohmyrust `audit` 读数（只读、非门）：`lightamer-blend` 既有代码按它口径有若干 `PROD_UNWRAP`/`SAFETY` 形状告警，本 lane 新增代码无 `.unwrap()`（测试除外）；`lightamer-oracle`/`lightamer-pipeline` 读数同基线形状。豁免与不使用理由记在此，不建 `.ohmyrust/`。

## 10. 挂账

- 产品接入（第 ④ 条）：pipeline 的 mask 分派仍只认 `Shape::Circle/Gradient/Ellipse`；`path_mask_roi` 目前无生产调用者。
- 性能：四处 OMP 循环串行化；全幅一帧的 ROI 光栅化耗时未测（本批只比浮点数组）。
- `MaskExtent` 尚未被上层消费（分组 fold 的 extent 合并留给接入批）。

## 11. 风险

- **越界读的边界**：feather 循环用 `points[i]` 配 `i < border_count`，上游同样假设 `border_count ≤ points_count`（几何生成时两者成对 push，实际相等；自交/塌缩臂另有补齐）。若将来出现 `border_count > points_count` 的内部数据，上游是越界读、Rust 会 panic（已登记为「不可达」类偏离）。
- **浮点环境差异**：门在 arm64 本机跑；`sqrtf`/`floorf`/`ceilf` 是硬件正确舍入指令，Rust 同值；跨架构（x86）未验证，本项目只支持 macOS arm64。
- **`f32` 下标级精度**：`(int)yy` 等截断在超大图像（>2^24 像素边）会失真；上游同病，判域外。
- **`extent=None` 只有自证断言**（`Some` 清成 0 的盒内像素在 `None` 下保留预填），没有对照架直比——ROI 探针恒传 extent（塔台要求）。上游该分支只少清区与写入，已由代码结构保证。

## 12. 自审处置

自审日志：`.work/gsd/phases/rust-core/waves/B141BP3-review.log`（首行 `PASS / 0 error + 3 minor`，3 条编号，UTF-8 已核）。实例自己重做了三处反向对照：`(count-1)→(count+1)` 绿、`xx>1→xx>0` 绿、`p0[1]` 的 `ceil→floor(y+0.5)` 红 6 个，与 §6 的 #5 / #9 / #17 逐条吻合；另加整像素级探针 `(count*1000)` 红 4 个，证明裁剪分支非恒等。三处 `git checkout -- crates/lightamer-blend/src/path.rs` 后 `git status --porcelain` 均为空。进程已确认退出（本 lane 无遗留 omp 实例）。

| # | 结论 | 处置 | 证据 |
|---|---|---|---|
| 1 | minor | **收**：§5 两处表格错误已改——行 4 的 ROI 改成实际值 `x=2800`；8a 改标「extent 覆盖整幅」，8b 换成半分辨率 ROI 并加「至少一个盒外像素」非空断言。 | §5 行 4 / 8a / 8b |
| 2 | minor | **收**：上游行号逐条重核并改正（`FLT_MIN` 4892-4893、环绕 5548-5573、`ymax=height` 5648-5653、extent 5612-5624、`!module` 5474、清区 5605-5623、移位 5514-5526、feather 5576-5591）。 | §2.1 / §2.5 / §4 |
| 3 | minor | **收**：`roi_without_extent_skips_the_clear` 换成非零预填 + extent 不覆盖整幅的半分辨率 ROI：断言 `Some` 清成 0 的盒内像素至少一个、且 `None` 在同一像素保持 0.25。原「零缓冲下 `None == Some`」的 no-op 论证删除。 | `path_oracle.rs` 该测试；17 tests 绿 |

## 13. 验收清单

- [x] 对照架四个片段由 `extract.sh` 逐字提取（`--check` 41/41、`--pincheck` OK），清单 37→41、总数守卫 426→430。
- [x] 新探针 `oracle_mask_path_roi` / `probe_mask_path_roi`，包装构造收成 `path_world_init`（既有 `oracle_mask_path_pts` 行为不变）。
- [x] 四个函数逐行转写 + 公开入口 `path_mask_roi` + `PathRoiOutcome` + `MaskExtent`。
- [x] 门：整幅逐位 + extent 四整数 + 返回值；11 个新用例覆盖四遍裁剪 / 环绕 / 两种哨兵 / extent 预填 / 双空间 / 空节点表；每条带 ROI 正对照。
- [x] 26 处反向对照全做并记录（含 6 处如实记「不红 + 机制」）。
- [x] 全套校验（§8）逐条真实命令与结果。
- [x] 文档：`path.rs` 模块文档、`lightamer-blend/README.md`、oracle `README.md`、本报告；无「待填」。
- [x] 提交：`feat(rust-core): transcribe the path mask ROI rasterizer`（13 文件，显式路径，无 `.mimosa` / `*.pid` / prompt / omp 日志），未 push。
- [x] 边界：`mask.rs` 只加 `MaskExtent`；既有 6 个 path 测试函数行未改；未跑 22 MP / `#[ignore]` 门。
