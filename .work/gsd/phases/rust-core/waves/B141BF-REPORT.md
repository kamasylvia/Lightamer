# B14-1bF 报告：三处「改坏不红」缺口的测试补齐（只动测试）

> 结论头：**完成**。三处缺口各补至少一条会红的门：①裁剪帧真实包围盒左缘/上缘四窗逐位门
> （circle/ellipse × 左/上）；②ellipse 形状标签的绝对哈希钉。全套 **1512 / 0 / 59**
> （基线 1510 + 2 个新增非忽略；无新 ignore）；`CI=1 cargo build --workspace --all-targets
> --locked` 零 warning、零 linker stderr；`Cargo.lock` 零改动、对照架 20/20 + PINCHECK OK。
> 反向对照 (a)(b) 逐窗实测红，(c) 十六个包围盒常数变体实测全绿并给出算术理由（§2.3）。
> 产品代码零改动：本批 diff 只有 `crates/lightamer-blend/src/mask.rs` 的 `mod tests`
> 与 `crates/lightamer-pipeline/tests/mask_oracle.rs` 的追加。

## 1 三处缺口与补的测试

### 1.1 缺口 1：轮廓点的坐标变换（circle + ellipse）无人守

`rasterize_circle`（`mask.rs:584` 一带的 `put` 闭包）与 `rasterize_ellipse`
（`mask.rs:854` 一带）都把**外沿轮廓点**经 `space.input_to_roi` 变换；既有六道裁剪门
（`cropped_circle_matches_oracle_bitwise` / `cropped_ellipse_matches_oracle_bitwise`）
的窗口都开在包围盒内部——轮廓变换只影响包围盒起点，窗口内网格点那一半的变换没动，
所以摘掉轮廓变换仍然逐位通过。补的门开在**真实包围盒起点**，窗口里只有轮廓变换决定
哪些像素被填。

新增测试：`crates/lightamer-pipeline/tests/mask_oracle.rs::cropped_edge_bands_match_oracle_bitwise`
（体例同既有裁剪门：`roi_uncropped` + `region_with_crop(..., CROP)` + `CropSpace::new(CROP[0], CROP[1])`）。

| 用例 | 形状（帧 5920×3950 未裁剪，裁剪 140/96，scale 1.0，grid 4） | 窗口 `(x, y, w, h)` | 对照架窗口内非零 | 断言 |
|---|---|---|---|---|
| `circle-left-band` | `center [0.5,0.5]`、`radius 0.25`、`border 0.05` | `(1628, 1856, 152, 48)` | 7056 / 7296 | ①非零 > 半窗 ②全部采样 `to_bits` 相等 |
| `circle-top-band` | 同上 | `(2744, 688, 152, 48)` | 6500 / 7296 | 同上 |
| `ellipse-left-band` | `center [0.5,0.5]`、`radius [0.30,0.18]`、`rotation 30`、`border 0.05`、等距 | `(1532, 1488, 152, 48)` | 7056 / 7296 | 同上 |
| `ellipse-top-band` | 同上 | `(2292, 824, 152, 48)` | 6180 / 7296 | 同上 |

窗口坐标的几何推导（写进测试的 `///` 注释）：

- 包围盒起点公式 = `floor(边缘 / grid) * grid − grid`（`mask.rs` 的 `bbxm`/`bbym` 在
  `iscale = 1` 时的等价形）。
- circle：`total = (0.25 + 0.05) * min(5920, 3950) = 1185`，中心未裁剪 `(2960, 1975)`；
  左缘 `2820 − 1185 = 1635`、上缘 `1879 − 1185 = 694`（裁剪帧）→ 起点 `(1628, 688)`。
- ellipse：`total_x = 0.35 * 3950 = 1382.5`、`total_y = 0.23 * 3950 = 908.5`；
  360 点轮廓（1° 步长）的实测极值：`xmin = 1679.4541`、`ymin = 927.7057`（未裁剪帧，
  用 float32 复算核对）→ 裁剪帧 `1539.45 / 831.71` → 起点 `(1532, 824)`。
- ellipse 上缘窗的 x 取向：ymin 的极值点是 n=229（φ=229°）那个采样点，`x = 2517.3406`
  （未裁剪）= `2377.34`（裁剪帧），不是中心 x=2820——窗 `(2292..2444)` 把它包住
  （塔台派发单未给此窗坐标，由几何算出，见 §5 偏差）。
- 半窗非零断言是前提检查：窗口若开偏（如按 `x=2820` 开椭圆上缘窗），对照架整窗为零，
  `assert_bits_eq` 会空过——实测该错窗 `nonzero 0/7296`，被 ① 拦下（本 lane 亲自踩过）。

### 1.2 缺口 2：ellipse 形状标签无绝对钉

`crates/lightamer-blend/src/mask.rs::tests::ellipse_snapshot_hash_is_pinned`：对
`ellipse_member()`（center `[0.5,0.5]`、radius `[0.3,0.2]`、rotation 30、border 0.05、
等距、opacity 1、不反转）钉住 `hash64() == 0x8bc6_93f1_c6e9_30df`（十进制
10071900283294265567）。常量在未改动代码上实算（先写 0 跑出实值再钉）。注释写明折序：
`len → tag 2 → opacity → invert → 六个 float（center x/y、radius x/y、rotation、border）
→ proportional`。circle 的绝对钉 `old_circle_snapshot_hash_is_pinned` 一行未动。

### 1.3 缺口 3（记录）

渐变没有外沿轮廓点，不存在 1.1 的缺口；其网格点变换由
`cropped_gradient_matches_oracle_bitwise` 钉住，本批无新增。

## 2 反向对照（逐条实测，跑完即 `git checkout --` 还原）

还原后每次均核：`git status --porcelain --untracked-files=no` 为空（输出 `STATUS-END`
前无任何行）。

### 2.1 (a) 摘掉 ellipse 轮廓点变换

`rasterize_ellipse` 的 `let point = space.input_to_roi([...]);` → `let point = [...];`：

```
test cropped_edge_bands_match_oracle_bitwise ... FAILED
assertion `left == right` failed: ellipse-left-band: pixel 5 differs
  (ours 0x00000000 = 0, oracle 0x3479f07b = 0.00000023277418)
```

上缘窗单独验证（临时把 `ellipse_cases` 两元素对调，跑完还原）：

```
ellipse-top-band: pixel 809 differs (ours 0x00000000 = 0, oracle 0x3161f120 = 0.0000000032878873)
```

两窗都红 ✓。

### 2.2 (b) 摘掉 circle 轮廓点变换

`put` 闭包 `let mapped = space.input_to_roi(point);` → 直接用 `point`：

```
circle-left-band: pixel 5 differs (ours 0x00000000 = 0, oracle 0x369a443e = 0.000004597502)
```

上缘窗单独验证（同上对调手法）：

```
circle-top-band: pixel 765 differs (ours 0x00000000 = 0, oracle 0x319252a6 = 0.0000000042585553)
```

两窗都红 ✓。

### 2.3 (c) 包围盒四个常数（`bbxm - 1`、`bb_xmax + 2`、`bbym - 1`、`bb_ymax + 2`）

逐个（去掉 `- 1` / 把 `+ 2` 改 `+ 1`）在两函数（circle / ellipse）各试一次，共 8 个变体；
再用窗口整体 +1 px（等价于形状相对网格挪 −1 px，覆盖另一种小数对齐）重跑 8 个变体。**16 次全部绿**
（`awk`/python 逐次改一处 → `cargo test ... cropped_edge` → `git checkout --` 还原）：

- 包围盒原点对齐窗（即上表四窗）：8/8 `test result: ok`。
- 窗口 +1 px：8/8 `test result: ok`。

算术理由（不是"没测到"，是**按构造不可见**）：

- `- 1`（`bbxm`/`bbym`）：设 `d = 边缘 − 窗口原点 ≥ 0`，`k = floor(d)/grid`（`as i32` 截断）。
  被跳过的填充带是 `[ (k−1)·grid, k·grid )`，它只插值第 `k−1` 与第 `k` 个节点；两节点的
  绝对坐标都 `≤ 边缘 − grid`（即都在形状外或边界上，`f = 0`），插值恒 0。去掉 `- 1`
  只是不再写这片 0。`d < 0` 或 `k = 0` 时旧值经 `clamp_i` 钳到 0，新值也是 0 或更小再钳 0，
  完全相同。
- `+ 2 → + 1`（`bb_xmax`/`bb_ymax`）：`c = ceil(d/grid)`，旧末节点 `c+2`、新末节点 `c+1`；
  被少写的填充带插值节点 `c+1` 与 `c+2`，两节点坐标 `≥ 边缘 + grid`，同样全 0。
  钳到 `gw−1` 时两值相同。
- 形状中心挪 1–3 px 只改变 `d` 的小数部分/整数部分，不改变上述两条不等式，故不可能翻红。
  为落实该指示，本 lane 用**窗口 +1 px** 覆盖另一小数对齐（几何上与形状 −1 px 等价），
  8 个变体仍全绿——差值记在 §5 偏差。

### 2.4 ellipse 形状标签 `2 → 3`

`Shape::Ellipse(_) => 2` 改 `3`：

```
test mask::tests::ellipse_snapshot_hash_is_pinned ... FAILED
  left: 4306634688707352376 (0x3bc43d6e8dc6d738)
 right: 10071900283294265567 (0x8bc693f1c6e930df)
```

同轮 `ellipse_hash_tracks_every_rendered_field` 仍 **ok**——正是"只有相对不变量"的缺口。
还原后 `git status` 干净。

## 3 测试数变化

- 基线（塔台核过）：1510 通过 / 0 失败 / 59 忽略。
- 本批新增非忽略测试 **2** 条：
  - `lightamer-pipeline` `mask_oracle.rs`：`cropped_edge_bands_match_oracle_bitwise`（+1）
  - `lightamer-blend` `mask.rs::tests`：`ellipse_snapshot_hash_is_pinned`（+1）
- 无新增 `#[ignore]`。全套实测：`rust-test: tests total passed=1512 failed=0 ignored=59`
  （`/tmp/b141bf-test.log` 末段，整份日志 `grep -c warning` = 1，唯一命中是测试名
  `cli_session_verify_warning_only_stays_zero`，无 warning 汇总行）。

## 4 全套校验（命令与实测结果）

| 检查 | 结果 |
|---|---|
| `Scripts/machine-guard.sh` | `GUARD PASS (heavy=0 free=52%)` |
| `CI=1 cargo build --workspace --all-targets --locked` | `Finished`；整份输出 `grep -c warning` = 0、`linker stderr`/`duplicate symbol` = 0（首次 5m05s，复跑 48s） |
| `CI=1 Scripts/rust-test.sh` | `passed=1512 failed=0 ignored=59`（8m29s，含 fmt + clippy 段） |
| `CI=1 cargo fmt --all --check` | `FMT-OK` |
| 同 `rust-test.sh` 第 17 行的 clippy（`-D warnings` + 六条 lint） | `Finished`，零诊断 |
| `cargo xtask check-no-iop-names` | `OK (97 names, 4 roots clean)` |
| `cargo xtask check-oracle-symbols` | `oracle-symbols OK: 3 archives, 464 global symbols, no duplicates` |
| `extract.sh mask --check`（带 `LIGHTAMER_DT_REF=…/refs/dt-master`） | 20 行 `OK:`（20/20） |
| `extract.sh --pincheck`（同上 env） | `PINCHECK OK: all dt fragments at 0217b5f1d5` |
| `git diff 085d968a..HEAD --stat` | 只有 `mask.rs`（+12）与 `mask_oracle.rs`（+88），见 §1；报告提交后追加报告文件 |
| `git diff 085d968a..HEAD -- Cargo.lock` | 空（0 行） |
| 删除守卫：`git diff 085d968a..HEAD -- '*.rs' \| grep -E '^-[^-].*\bfn '` | 0 行 |

## 5 偏差（以源码为准）

1. 塔台派发单给的 ellipse 左缘窗 `(1532, 1488, 152, 48)` 与 circle 两窗实测一致、直接采用；
   ellipse **上缘窗**未给坐标，本 lane 按几何算出 `(2292, 824, 152, 48)`（见 §1.1），
   并实测非零 6180/7296。
2. 塔台对 ellipse 上缘的几何估计（"最上点 = 未裁剪坐标 − 裁剪"）隐含上缘点在形状中心 x 附近；
   实算上缘极值点在 `x=2517.34`（未裁剪，n=229 采样点）——按 `x=2820` 开窗会整窗落空
   （实测 `nonzero 0/7296`，
   已被测试的 ① 断言拦下后改正）。
3. (c) 的"形状中心挪 1–3 px"用"窗口 +1 px"替代（几何等价、只差一个符号），未另写四套窗口；
   结论（不可见）与算术理由均不变。
4. `extract.sh mask --pincheck` 这一写法会把 20 个片段重写一遍（`wrote:`，内容逐字节相同、
   `git status` 干净），verdict 行要 `extract.sh --pincheck` 才打印；两者都跑了。
5. `cargo fmt --all` 对新增测试尾部多出的一个空行做了一次格式化（本批唯一格式改动，属新增块内）。

## 6 挂账

- 22 MP 整链门（内存线打开时）未跑——本批不需要（红线 5），且派发单明确"不要跑 `#[ignore]` 门"。
  塔台补跑时，新门可作快测哨兵：轮廓变换一旦被摘，四窗在快测即红，不必等 22 MP。
- 其余两个形状（gradient）的边界类缺口经检查不存在（§1.3），无需挂账。

## 7 风险

- 四窗都钉在 `scale = 1.0`（grid 4）的裁剪帧上；非 1.0 scale 下轮廓变换的缺口仍靠既有门，
  但它们的窗口同样在包围盒内部——若未来在 `scale < 1` 上动轮廓变换，仍可能逃逸。本批按派发
  范围（塔台实测的两档窗）补，未扩展。
- bbox 常数的 16 个变体全绿是"按构造全零带"的结论，不是覆盖率的空白：任何**真正缩窄**
  包围盒到形状内部的改动（如把 `- 1` 换成 `- 3`）会直接切掉非零像素，那类改动由现有窗覆盖。

## 8 自审处置

见 `B141BF-review.log`（独立只读 omp 实例写入）。结论头 **`PASS / 0 error + 1 minor`**，
编号条目数 1 = 首行 N 之和（`grep -cE '^[0-9]+\. '` = 1），UTF-8 合法（perl `Encode::FB_CROAK`
判定通过）。评审实例亲跑：pipeline `mask_oracle` 8 passed、blend `mask::` 7 passed；反做 (a)(b)
读数与 §2.1/§2.2 逐字一致；反做 (c) 仍绿；tag 2→3 红；四窗非零 `7056/6500/7056/6180 ÷ 7296`
与 §1.1 一致。

- 处置（minor，已修）：报告原写「ellipse 上缘极值点 `x = 2511`（未裁剪）」，评审复算实为
  `n=229, x=2517.3406`（裁剪帧 2377.34；次低点 n=228 / n=230 同在 2496–2539）。本 lane 用
  float32 独立复算确认（`argmin` 输出 `(229, 2517.3406, 927.7057)`），已改 §1.1 与 §5 两处
  数字；`ymin`、包围盒起点与四窗断言不受影响（2517.34 仍在窗 2292..2444 内）。无 error。

## 9 验收清单

- [x] 缺口 1：circle/ellipse × 左/上四窗逐位门（`cropped_edge_bands_match_oracle_bitwise`，
      非零前提断言 + `assert_bits_eq`）——反向对照 (a)(b) 逐窗红（§2.1/§2.2）。
- [x] 缺口 2：`ellipse_snapshot_hash_is_pinned` = `0x8bc6_93f1_c6e9_30df`；tag 2→3 红（§2.4）。
- [x] 缺口 3：记录（渐变无轮廓点，§1.3）。
- [x] 反向对照 (c)：16 个变体实测 + 算术理由（§2.3）。
- [x] 既有七条逐位门照绿（全套 1512 通过）。
- [x] 产品代码零改动；`Cargo.lock` 零改动；对照架零改动（20/20 + PINCHECK OK）。
- [x] 提交：`0c1eeffa test(mask): pin the cropped outer edges and the ellipse hash`（显式路径
      `git add`；未 push）。
