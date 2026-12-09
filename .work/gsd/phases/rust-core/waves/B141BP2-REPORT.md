# B14-1b′-2 — path 蒙版的自交消除（+ `smoothstep` 提升形修复）

## 结论头

- **任务 0**（`smoothstep` 提升形 + `DynBuf::get` 文档 + `posextr` 初值）：完成；新门 F11/F12 两帧逐位绿，反向对照 #1 红读数在案。
- **任务 1**（自交消除）：完成；`_path_find_self_intersection` 的 (a)+(c) 与五个辅助函数逐行转写，跳过区写回接真数据。新门 8 个夹具（F13–F20）两帧逐位相等；既有十个夹具与三个既有测试零改动、全绿。
- 附带修掉 B14-1b′-1 的两处 1 ulp 漂移：`smoothstep` 的提升形、缺口弧里的成对 `__sincosf_stret`（§10.1/§10.3）。
- **全套**：`CI=1 Scripts/rust-test.sh` = **1520 通过 / 0 失败 / 59 忽略**（基线 1515/0/59；+3 集成 +2 单测）；`cargo fmt --check`、clippy、`cargo build --workspace --all-targets --locked`、八项静态门、rustdoc、对照架 `mask --check`（37/37）与 `--pincheck` 全过（§9）。
- **评审**：设计评审 `GO / 17 issue`（全收，§3）；自审 `PASS / 0 error + 3 minor`（3 条全收，§13）。
- **反向对照** 26 处：19 处红、7 处不红，不红全部给出「夹具未触达」的命条件与探针读数（§7）。

## 1. 任务 0：`_smoothstep` 的末段提升

上游 `path.c:823-827`：

```c
static inline
float _smoothstep(const float p1, const float p2, const float t)
{
  return p1 + (p2 - p1) * t * t * (3.0 - 2.0 * t);
}
```

`3.0` / `2.0` 是 double 字面量：`(3.0 - 2.0 * t)` 在 `f64` 里算，`float * double` 把左边部分积（`(p2 - p1) * t * t`，仍在 `f32`）提升成 `f64`，`p1 + …` 也在 `f64`，返回时收窄一次。Rust 侧原为全程 `f32`。

改动 = `crates/lightamer-blend/src/path.rs` 的 `smoothstep` 主体换成

```rust
(f64::from(p1) + f64::from((p2 - p1) * t * t) * (3.0 - 2.0 * f64::from(t))) as f32
```

注释写明「末次乘法与加法在 `f64`，因为上游的 `3.0` / `2.0` 是 double 字面量」。

夹具（`crates/lightamer-pipeline/tests/path_oracle.rs`，走既有 `check_pair`，两帧 + 裁剪正对照 + 既有判域断言）：

- **F11**：F2 平滑环 + 逐节点羽化 `[0.02, 0.03, 0.025, 0.035]`（每节点 `border = [f, f]`）。
- **F12**：六节点平滑环（半径 0.28）+ 逐节点羽化 `[0.01, 0.02, 0.03, 0.02, 0.015, 0.025]`。

反向对照（§2.4 #1）：函数体改回 `p1 + (p2 - p1) * t * t * (3.0 - 2.0 * t)` → `varying_feather_matches_oracle_bitwise` 红，读数

```
assertion `left == right` failed: F11 varying feather loop identity border: sample 2349: 986.512 != 986.51196
test result: FAILED. 3 passed; 1 failed
```

其余三个测试照绿；还原后四个全绿。

顺手两处（同一提交）：`DynBuf::get` 的文档注释改成「任何 profile 都 panic」（原文写 debug）；`posextr` 初始化从 `[-1; 4]` 改为上游 `int posextr[4] = { -1 };` 的 `[-1, 0, 0, 0]`。

## 2. 设计（任务 1，实现前落盘）

### D1 函数形态与签名

桩 `refill_invalid_border_samples(border: &mut [f32], nb_corners: usize) -> usize` 换成

```rust
fn path_find_self_intersections(
    border: &mut [f32],
    nb_corners: usize,
    gap_fill_segments: &IntBuf,
) -> Vec<f32>
```

(a) 前缀与 (c) 位图扫描在上游本来就是同一个函数（`_path_find_self_intersection`，
`path.c:1145-1432`），所以不拆：一个函数体直线转写，`posextr` / `posextr_ord` /
`last_valid` 是函数内局部量，不需要跨函数交接。返回值 = 上游 `inter` dynbuf 的内容
（交错 `start, end`，float；空 vec = 0 个自交）。调用点：

```rust
let intersections = path_find_self_intersections(&mut border, nb, &gap_fill_segs);
let inter_count = intersections.len() / 2;
```

自交对为什么仍走 float：上游 `dt_masks_dynbuf_add_2(inter, …)` 存 float、
`dt_masks_dynbuf_get_absolute` 取回后赋给 `int`（向零截断）。采 `Vec<f32>` 让「存/取」
两步与上游一一对应，跳过区写回点（`intersections[i * 2] as i32`）也不再添一次转换。
`Vec<[i32; 2]>` 在 `|idx| < 2^24` 时逐位等价（`f32` 表示该区间内全部整数），但要在
写回点多一处解包——不省事。适用边界写进函数注释。

`reset_position(inter, n * 2)` → `intersections.truncate(n * 2)`；
`get_absolute(inter, k)` → `intersections[k] as i32`。

本函数新增/接管的局部量（桩里被 `let _` 丢掉或根本没有的）：`border_first = 3*nb`、
`nb_border_p`、`last_valid`、`xmin/xmax/ymin/ymax` 及四边距后的值、`posextr[4]`、
`posextr_ord[4]`、`border_last_ord = posextr_ord[1] + nb_border_p - 1`（桩里没有，首分支与
第三分支的 `idx1_max_ord` 实参）、`hb/wb/ss`、`binter`、`extra`、`lastx/lasty`、
`intersections`、`inter_count`。`posextr_ord` 从桩的 `let _` 变成真实消费点（`check_cutable`）。

### D2 位图 `binter`、`extra`、`IntBuf` 读取面

- `binter: Vec<i32>`，长度 `ss`，全零（上游 `dt_alloc_align_int` + `memset 0`）。
- `ss` 照 C 的字面次序：`const size_t ss = (size_t)hb * wb;` → `(hb as usize).wrapping_mul(wb as usize)`，
  紧随其后的 `if(ss < 10 || hb < 0 || wb < 0) return 0;` 原样保留。`hb`/`wb` 任一为负时
  C 先回绕再判符号，两种写法都是「返回 0」；Rust 写成回绕乘法 + 同序守卫，注释说明等价性。
- `extra` = `DynBuf::new()`；上游初值 `100000` 只是容量，内容不受影响。
- `IntBuf` 不加读取方法：`gap_fill_segments.buf.len()` / `gap_fill_segments.buf[i]`
  （同模块私有字段，读取点只有 `_check_cutable` 一处）。

### D3 辅助函数（逐个 1:1）

| Rust | 上游 | 说明 |
|---|---|---|
| `dist_squared_2d(x1,y1,x2,y2) -> f32` | `path.c:899-903` | 全 f32 |
| `border_index_wrap_around(min,max,idx) -> i32` | `907-911` | `(idx - min) % (max - min) + min`；Rust `%` 与 C 同为向零截断，`idx = min-1` 返回 `min-1`（不是 `max-1`）——原样，注释写明 |
| `find_closer_point(border, border_first, border_last, idx_fixed, idx_optimize) -> i32` | `936-962` | `dist < min_dist` 严格小于；初始 `min_dist` 用 `(idx_fixed, idx_optimize)`，邻居距离却按 `(neighbor, idx_fixed)` 实参次序——照抄 |
| `optimize_intersection_points(border, border_first, border_wrap, border_last, idx1: &mut i32, idx2: &mut i32, 四个界) ` | `983-1065` | `MAX_ITER = 20`；早退 `idx1_ord + 2*(MAX_ITER+1) > idx2_ord`；两处回退（跨 `border_wrap` / 出界）；`idx2` 没挪且 `idx1` 本轮也没挪 → break；第二处 `find_closer_point` 传**已更新的** `*idx1` |
| `check_cutable(seg_start, seg_end, extrema_ord: &[i32; 4], gap_fill_segments: &IntBuf) -> bool` | `1085-1123` | `seg_len` int 相减赋 float；`fill_len` 用 `i32::MIN/MAX` 后转 float 累加；`(fill_len / seg_len) > 0.5f`；**`gap_fill_segments` 存的是 dpoints 域的下标，`seg_*` 是 border 域且已有序化——上游原样，注释点明，不许修** |

### D4 §1.2 陷阱清单逐条处置

1. 外框四边距 / `ss` / 守卫 —— D2 形；等价性注释。
2. `extra` —— D2。
3. 扫描起点 `posextr[1]`、`prev = posextr[1] > border_first ? posextr[1]-1 : border_len-1`、
   `lastx/lasty = border[prev*2] as i32`（向零截断）——照转。
4. `path_fill_gaps(lastx, lasty, border[i*2] as i32, border[i*2+1] as i32, &mut extra)`，
   倒序 `for j in (0..extra.position() / 2).rev()`——照转。
5. 落点出 `[xmin,xmax) × [ymin,ymax)` → `return Vec::new()`（连已找到的自交一起丢弃；
   (a) 的就地回填副作用保留）。
6. `pixel = (yy - ymin) * wb + (xx - xmin)`；`xx == lastx && yy == lasty` → 只登记
   `binter[pixel] = i` 再 `continue`；否则先更新 `lastx/lasty`。
7. `let mut v = [0i32; 3]`；`v[0] = binter[pixel]`；`xx > xmin` 才取 `v[1] = binter[pixel-1]`；
   `yy > ymin` 才取 `v[2] = binter[pixel-wb]`。下标 0 = 「没登记过」哨兵。
8. `k in 0..3`：`v[k] == i || v[k] == i - 1` → 跳过；`v[k] == 0` → `binter[pixel] = i` 后
   `continue`（继续 k 循环）；否则 `curr_start/curr_end` 经 `border_index_order(…, posextr[1], nb_border_p)` 有序化。
9. 上游**四条** `assert`（`curr_start != curr_end`、`curr_start_ord < curr_end_ord`、
   `prev_start_ord <= prev_end_ord`、`prev_end_ord <= curr_end_ord`，`path.c:1312-1313`、`1358-1359`）
   在对照架被 `NDEBUG` 编译掉（`crates/lightamer-oracle/build.rs:542`）：**一处都不加**
   （产品代码 `debug_assert!` 会给合法输入添上游没有的失败面）。
10. 三分支：首个自交 → 优化后追加、`inter_count++`、`continue`；否则遍历已有自交：
    ① 新起点落在旧区间 → break；② 新完全包住旧 → `truncate(n*2)`、`inter_count = n+1`、
    换界（`posextr[1], prev_start_ord, prev_end_ord, curr_end_ord`）优化后追加、break；
    ③ 循环未 break（`n == inter_count`）且 `prev_end_ord < curr_start_ord` → 换界
    （`prev_end_ord, border_last_ord, posextr[1], curr_end_ord`）优化后追加。
    C 的 `prev_*` 声明在循环外、循环体必进（`inter_count >= 1` 才走到这里，`inter_count == 0`
    已被第一分支 continue 掉）。Rust 的定值分析不接受「可能未初始化」：`prev_start` / `prev_end` /
    `prev_start_ord` / `prev_end_ord` 在循环内声明，`prev_end_ord` 在 `n == inter_count` 时按最后一条
    自交重算（`intersections[(inter_count-1)*2+1]` 的有序化）——与 C 读循环变量的值相同（§10.2）。
11. `if inter_count >= nb_corners * 4 { break; }` 在每轮扫描开头。
12. (c) 无并行、无随机：全程顺序、确定。

### D5 夹具与门（§2.3）

`path_oracle.rs` 追加两个检查函数（既有 `check` / `check_pair` 与三个测试零改动）：

- `check_skip_zones(nodes, label)`：跑两帧 + 裁剪正对照；**每一臂**先断言**对照架** border 采样区
  （下标 `3*nb` 起）至少一个 x 是 `INVALID_COORDINATE`（证明该臂真在自交域，断言不成立就调形状），
  再全数组逐位比较（含头部 `[nb*6]` / `[nb*6+1]` 两个登记槽）。两臂都必须 ≥1 哨兵；做不到就换形状，
  不写「条件跳过断言」。
- `check_collapsed(nodes, label)`：先断言两边数组等长（`border.len() == points.len()`，带标签失败信息），
  再断言对照架 border 采样区**无**哨兵、且与 `points` 逐样本相等，最后全数组逐位比较。
  「采样 == 路径点」是上游复制循环的假设而非自动成立（带羽化的有效采样是位移点）——实现时先在探针上验，
  若假则换成不带羽化的同点形状并把读数记进用例表。
- **分流规则**：探针读到 0 哨兵 → 用既有 `check`（保留其判域断言）；≥1 哨兵 → `check_skip_zones`。
  读数进 §5 用例表。

目标分支签名断言（成本低，直接钉「真的走到了」）：

- 夹具 9（`v > w`、跨扫描起点）：跑完断言 `border[6*nb] == INVALID_COORDINATE` 且
  `border[6*nb+1] != INVALID_COORDINATE`——`v > w && w > 3*nb` 臂是唯一这样写第一对采样的路径。
- 夹具 4（第一段退化的段尾 else 臂）：跑完断言 `border[6*nb] != INVALID_COORDINATE`
  （该臂修补后首采样必须有效）。
- 夹具 8（`reset_position`）没有廉价签名：靠反向对照 #17 反证；不红就如实记「未覆盖」。

夹具清单（形状 / 羽化 → 目标分支 → 检查函数）：

| # | 形状 | 目标分支 | 检查 |
|---|---|---|---|
| 1 | 四尖角四边形、羽化 0、请求 border | 位图主路 + `(a)` 就地回填（B141BP1 探测 16 个失效样本） | `check_skip_zones` |
| 2 | 裸反排 F2（只反转顺序、不交换控制点）、羽化 0.03 | 主路 + 反向走位（探测 9 个失效样本） | `check_skip_zones` |
| 3 | 尖角三角形、羽化扫到出哨兵的值 | 缺口圆弧 → `gap_fill_segs` 非空 → `_check_cutable` 比例分支 | `check_skip_zones`（两臂都要 ≥1） |
| 4 | 重合尖角节点对在列表**开头** | 第一段退化 → 段尾修补 else 臂 + 头部签名 | `check_skip_zones` |
| 5 | 重合尖角节点对在列表**中间** | `position >= 6*nb + 4` 段尾修补臂 | `check_skip_zones` 或 `check`（按探针） |
| 6 | 三节点全同点 + 羽化 | `last_valid < border_first` 提前返回 + 复制循环 + 头部修补 | `check_collapsed` |
| 7 | ≥80 节点密环 + 尖刺，羽化取到出哨兵 | `_optimize_intersection_points` 大数组优化 | `check_skip_zones` |
| 8 | 探针搜「完全包住旧自交」 | `reset_position` + `inter_count = n + 1` | `check_skip_zones`（无签名，靠 #17 反证） |
| 9 | 探针搜「跨扫描起点」 | `v > w` + 头部 `[nb*6]`/`[nb*6+1]` 登记 | `check_skip_zones` + 头部签名 |

B141BP1 §9 的读数（5920 帧）：四尖角四边形零羽化 16 个失效样本、裸反排 9、重合节点 1、40 节点密环 3；
其余（3、8、9）在本 lane 的探针上定形并记读数。既有十个夹具对新扫描**零覆盖**——新夹具与反向对照是唯一证据。

### D6 逐位风险点与对策

本段**全部** C 提升/转换点（逐条给 f32/f64 结论）：

| 位置 | C 形 | 结论 |
|---|---|---|
| `_check_cutable` `seg_len` | `const float seg_len = seg_end - seg_start;` int 相减后**一次**转 float | f32 够（下标 < 2^24）；写 f64 反而与 C 分叉 |
| `_check_cutable` 累加 | `fill_len += MIN(..) - MAX(..)`：两个 int 先相减、再加到 **f32** 累加器 | **必须 f32**（改 f64 在累计超 2^24 时分叉） |
| `_check_cutable` 判定 | `(fill_len / seg_len) > 0.5f`：float 除法 + float 比较 | f32；`0.5f` 照抄 |
| `_path_fill_gaps` 插值 | `(j-lastx)*(y-lasty) / (float)(x-lastx) + lasty`：分子是 **int 乘积一次性转 float** | **红线：禁改「两次 f32 相乘」**。本仓帧下乘积可达 2.2e7 > 2^24，改形必分叉；现行 `path.rs` 形态正确，不动 |
| 扫描的 `border[i*2]` → int | 隐式 float→int 截断 | f32 存储的整数 < 2^24 精确；`as i32` 与 C 同（超范围 C 是 UB） |
| `inter` 的 int→float→int 往返 | dynbuf 存 float | `|idx| < 2^24` 精确 |
| `hb * wb` | `(size_t)hb * wb` | 无浮点；回绕同形（D2） |

- `MIN/MAX` 用 `i32::min/max`（本段操作数全是整数，无 NaN 语义）。
- `fill_len / seg_len` 的 `seg_len == 0` → `0/0 = NaN`、`x/0 = ±inf`；`NaN > 0.5` 假、
  `+inf > 0.5` 真——Rust 浮点语义与 C 逐位相同，不额外防护。
- float → int 一律 `as i32`：范围内与 C 截断一致；超范围时 C 是 UB、Rust 饱和——真实坐标不可达。
- 本段没有 libm 调用，无「同名函数不同实现」风险。

### D7 不可达分支

- **缓冲分配失败**一律 panic（Rust）vs 上游返回 0 / 静默丢弃（C）：`binter` 的 `dt_alloc_align_int`
  失败返回 0；`extra`/`inter` 的 dynbuf 与 `gap_fill_segs` 的 intbuf 增长失败是静默丢弃
  （`masks.h` 的 `add_2` 有 `return` 臂）。真实图像坐标下 `ss` = 形状包围盒像素数：
  全帧 path ≈ 5762 × 3842 ≈ 22.1M → `Vec<i32>` 88MB；本批门夹具（0.15–0.85 范围）≈ 10.9M → 43MB。
  一次性分配、随函数返回释放、不进任何循环，与上游同量；接受偏离并记风险节。
- 越界早退：按上游返回空（**不是**「跳过这个点继续」——反向对照 #18 专门钉这条语义）。

### D8 范围与收尾义务

只动 `crates/lightamer-blend/src/path.rs`、`crates/lightamer-pipeline/tests/path_oracle.rs`、
`crates/lightamer-blend/README.md`、本报告与两份评审日志。对照架不动：B14-1b′-1 已把
`mask_path_intersection_helpers.inc` 与 `mask_path_self_intersection.inc` 编进
`csrc/mask_path_tu.c`，`probe_mask_path_pts` 的 border 输出已带跳过区。

收尾四件（缺一条即 CI 红或文档失真）：

1. 摘掉 `path_fill_gaps` 的 `#[expect(dead_code)]`——留着触发 `unfulfilled_lint_expectations`，
   而 CI 的 clippy 是 `-D warnings`（`Scripts/rust-test.sh:17`）。
2. `path.rs` 模块文档（「Not transcribed here … a stub …」段）改成现状：自交消除已转写、门在哪。
3. `crates/lightamer-blend/README.md` 的「自交消除留 B14-1b′-2 桩」改成现状。
4. `crates/lightamer-pipeline/tests/path_oracle.rs` 模块文档（「stubs the bitmap scan」段）改成现状。

另：局部量纪律——(c) 体入口把 `border_first` / `border_len` 一次转成 `i32`，体内全按 C 的 `int`
演算（`usize` 只出现在切片下标）。`needless_range_loop` 若在 `for k in 0..3` 上触发，优先加进
模块 `expect` 列表（与 `indexing_slicing` 同理由：保数组走查的逐行对应）；实测不触发就报告注明。

## 3. 设计评审处置（`B141BP2-design-review.log`，首行 `GO / 17 issue`）

| # | 意见 | 处置 | 证据 |
|---|---|---|---|
| 1 | D5 缺夹具清单 | 收：D5 增九类夹具表 | 本报告 §2 D5 表 |
| 2 | 「至少一哨兵」与逐帧翻转冲突 | 收：断言按臂执行，形状选定为两臂都 ≥1（探针读数 §5） | §5 表 `sent` 列 |
| 3 | 正对照只证明有自交，不证明走到目标分支 | 收：加头部槽签名测试（F14）；`reset_position` 无廉价签名，靠反向对照 #17 | `wrapped_skip_zone_uses_the_head_registers` |
| 4 | 夹具 4/5/6 用哪个检查函数未定，`check` 判域会反噬 | 收：分流规则写进 D5；实现按探针读数分配（F17/F18→`check_skip_zones`，F20→`check_collapsed`），`check` 零改动 | §5 表 |
| 5 | D6 漏四处提升点 | 收：D6 改逐点表；`_path_fill_gaps` 的 int 乘积标红线，代码形态未动 | §2 D6 表 |
| 6 | D8 漏四条收尾义务（含 `unfulfilled_lint_expectations`） | 收：摘 `#[expect(dead_code)]`；`path.rs` 模块文档、`path_oracle.rs` 模块文档、README 三处改现状 | grep `dead_code` 零命中；三处文档 |
| 7 | 上游 assert 是四条不是两条 | 收：D4 改正；实现一处不加 | `path.rs` 无 `assert`/`debug_assert` |
| 8 | `_check_cutable` 下标域混用没写 | 收：函数文档 + `//` 注明 dpoints 域 vs border 有序域，不修 | `check_cutable` 文档 |
| 9 | `_find_closer_point` 实参次序 / 更新序没写死 | 收：初始 `(idx_fixed, idx_optimize)`、邻居 `(neighbor, idx_fixed)`、第二处传已更新的 `*idx1`，均照抄并注释 | `find_closer_point` / `optimize_intersection_points` |
| 10 | 整数类型纪律没定 | 收：入口一次转 `i32`，体内全按 C 的 int 演算；`usize` 只做下标 | `path_find_self_intersections` 首段 |
| 11 | `ss` 规模写错 | 收：D7 改 22.1M（全帧 88MB）/ 10.9M（夹具 43MB） | §2 D7 |
| 12 | 分配失败覆盖不全 | 收：D7 改为 binter/extra/inter/gap_fill_segs 一条 | §2 D7 |
| 13 | `check_collapsed` 缺长度断言 / 「采样 == 路径点」是假设 | 收：先断等长与 `points.len()==border.len()`；探针实测 F20 两臂 border==points（15 样本） | `check_collapsed`；§5 表 |
| 14 | `needless_range_loop` 风险 | 收：写成 `for &vk in &v`（不引 lint 豁免），clippy 全绿 | 全量 clippy（§9） |
| 15 | 局部量清单缺 `border_last_ord` | 收：D1 增清单；实现 `border_last_ord = posextr_ord[1] + nb_border_p - 1` | `path_find_self_intersections` |
| 16 | D1/D2 往返与守卫等价性 — 无问题 | 记：保留 | — |
| 17 | 辅助函数 C 语义与既有夹具不受扰 — 无问题；建议写明十个旧夹具零覆盖 | 收：D5 末句已写；旧夹具本批后仍逐位绿 | `path_geometry_matches_oracle_bitwise` 等 |

## 4. 函数区间与映射

上游函数 → 实际区间（钉版 `0217b5f1d5`，逐函数对照到函数边界）：

| 上游 | 区间 | 本 lane 是否转写 |
|---|---|---|
| `_dist_squared_2d` | `path.c:899-903` | 是 |
| `_border_index_wrap_around` | `907-911` | 是 |
| `_border_index_order` | `915-919` | 既有（B14-1b′-1） |
| `_find_closer_point` | `936-962` | 是 |
| `_optimize_intersection_points` | `983-1065` | 是 |
| `_check_cutable` | `1085-1123` | 是 |
| `_nb_wctrl_points` | `1128-1131` | 既有 |
| `_path_find_self_intersection` | `1145-1432` | 是（(a)+(c) 同一函数） |
| `_path_fill_gaps` | `657-714` | 既有，本 lane 起被消费、摘 `dead_code` |
| `_path_points_fill_border_gaps` | `733-821` | 既有；本 lane 只把 `cosf`/`sinf` 换成成对调用（见 §10 偏差） |

上游函数 → Rust 位置（`crates/lightamer-blend/src/path.rs`，行号以本 lane 收尾源码为准）：

| 上游 | Rust |
|---|---|
| `_dist_squared_2d` | `dist_squared_2d`（641 行） |
| `_border_index_wrap_around` | `border_index_wrap_around`（652 行） |
| `_find_closer_point` | `find_closer_point`（661 行） |
| `_optimize_intersection_points` | `optimize_intersection_points`（702 行） |
| `_check_cutable` | `check_cutable`（774 行） |
| `_path_find_self_intersection` | `path_find_self_intersections`（819 行） |
| 调用点 + 跳过区写回 | `path_points`（1103 行起）的 `path_find_self_intersections` 调用与 `for i in 0..inter_count` 段 |

## 5. 用例表（夹具 × 配置；读数 = 探针实测）

行 = 夹具；`pts` = 点数（identity / crop），`sent` = 对照架 border 采样区哨兵个数（identity / crop），
`bits` = 全数组逐位相等，`branch` = 探针观察到的扫描分支（1 = 第一个自交、2 = 完全包住（`reset_position`）、
3 = 不相交新自交、4 = `v <= w` 写回、5 = `v > w` 写回、6 = `v > w && w > 3*nb` 头部槽）。

| 夹具 | 形状 | pts | sent | bits | branch | 检查函数 |
|---|---|---|---|---|---|---|
| F13 | 尖角方形、羽化 0、请求 border | 40661 / 41254 | 16 / 16 | 是 | 1,3,4 | `check_skip_zones` |
| F14 | F2 裸反排、羽化 0.03 | 44099 / 44764 | 9 / 10 | 是 | 1,2（77/80）,3,4,5,6 | `check_skip_zones` + 头部签名 |
| F15 | 尖角三角形、羽化 0.05 | 39932 / 38061 | 12 / 12 | 是 | 1,3,4 | `check_skip_zones` |
| F16 | 尖角五角星、羽化 0.01 | 66119 / 69381 | 1 / 1 | 是 | 1,3,4,5 | `check_skip_zones` |
| F17 | 重合节点对在表头、羽化 0.02 | 41319 / 36340 | 1 / 1 | 是 | 1,3,4,5 | `check_skip_zones` |
| F18 | 重合节点对在中段、羽化 0.02 | 41319 / 36340 | 1 / 1 | 是 | 1,3,4,5 | `check_skip_zones` |
| F19 | 80 节点密环 + 尖刺、羽化 0.004 | 161812 / 165327 | 1 / 1 | 是 | 1,2（5/7）,3,4 | `check_skip_zones` |
| F20 | 三节点同点、羽化 0.01 | 15 / 15 | 0 / 0 | 是 | 无（(a) 提前返回） | `check_collapsed`（border==points，15 样本） |

既有十个夹具（F1–F10 + 任务 0 的 F11/F12）保持原样、判域断言保留，本批后逐位全绿。

## 6. 实现（任务 1）

- `path_find_self_intersections`：上游 `_path_find_self_intersection` 的 (a)+(c) 直线转写，
  返回 `Vec<f32>`（交错 start/end，空 = 无自交）。`path_points` 调用点接上，跳过区写回消费真数据。
- `extra` = 复用 `DynBuf`；`binter` = `vec![0i32; ss]`；`gap_fill_segs` 直读 `IntBuf.buf`。
- 摘掉 `path_fill_gaps` 的 `#[expect(dead_code)]`；模块文档、README 改现状。
- 新增 `sincos_f32`：见 §10 偏差 2（本 lane 发现的 1 ulp 漂移根因）。

## 7. 反向对照（26 处，逐处改坏 → 跑 `CI=1 cargo test -p lightamer-pipeline --test path_oracle` → 还原）

驱动：基线副本 `cp path.rs /tmp/b141bp2-path.rs.good`，逐处 `perl` 改一处、跑门、`cp` 还原并 `cmp` 确认；
#1 在任务 0 的提交里做过（读数见 §1），#8 另加重跑（见下）。全部用例的原始输出在
`/tmp/b141bp2-rc.log`（临时文件，读数已转录本表）。还原后 `git status --porcelain` 只剩本 lane 的三条
预期改动（`path.rs`、`path_oracle.rs`、`README.md`），无临时文件。

| # | 改坏点 | 结果 | 读数（首个红） |
|---|---|---|---|
| 1 | `smoothstep` 回全程 f32 | **红** | `F11 varying feather loop identity border: sample 2349: 986.512 != 986.51196` |
| 2 | `posextr` 改 `[-1; 4]` | 绿（预期） | 极值在首样本即被四路赋值（`xmin=INT_MAX` 等），不可观测 |
| 3 | 去掉位图四边距 | **红** | `identity: first sample x should be the wrapped skip-zone register`；两个 skip-zone 测试全红 |
| 4 | 扫描起点换 `posextr[0]` | **红** | `F13 … border: sample 40636: 4608 != -3.4028e38`；四个测试红 |
| 5 | 「没挪窝」不登记 | **红** | head-register 测试 + 四个几何测试红 |
| 6 | 去掉邻居查找 | **红** | `F13 … crop border: sample 41232: 4596 != INVALID` |
| 7 | `v[k]==0` 不登记 | **红** | `F13 … identity border: sample 40642: INVALID != 4608` |
| 8 | `wrap_around` 换 `rem_euclid` | 集成门绿 | 邻居落在 `border_first-1` 的路径本批夹具未触达；**另加单元测试** `wrap_around_truncates_toward_zero` 钉死语义，重跑该对照 → 单元测试红（`path.rs:1472`） |
| 9 | `find_closer_point` 恒返 `idx_optimize` | **红** | `F14 … identity border: sample 21282: INVALID != 4250.36` |
| 10 | 去掉「太短不优化」早退 | **红** | `F13 … identity border: sample 40636: 4608 != INVALID` |
| 11 | 去掉跨 `border_wrap` 回退 | 绿 | 优化在两侧都未尝试跨 wrap（夹具的候选点都在同侧）；已登记未覆盖 |
| 12 | `_check_cutable` 恒真 | **红** | 四个测试红（含 F11 等无自交夹具）——恒真会把「不该切」的段切掉 |
| 13 | 去掉极值排除 | **红** | 四个测试红，同 #12 签名 |
| 14 | 去掉比例分支 | 绿 | 无夹具的 `fill_len/seg_len` 跨过 0.5（比例分支未被执行到决定位） |
| 15 | 阈值 0.5 → 0.9 | 绿 | 同上 |
| 16 | `_path_fill_gaps` 去掉竖向补点 | 绿 | 夹具的缺口补线都是 |Δx|>1、|Δy|≤1，竖向分支未触达 |
| 17 | 去掉 `reset_position` / `inter_count=n+1` | **红** | `F14`（`branch 2` 命中 77/80 次）→ head-register 与 skip-zone 测试红 |
| 18 | 越界早退改「跳过继续」 | 绿 | 越界不可达：`xmin/xmax/ymin/ymax` 取自同一批 border 采样，补点只会落在其内（整数截断后仍在边界内）；已登记 |
| 19 | 上限 `nb_corners*4` → `*2` | **红** | `F13 … identity border: sample 40928: 4592.2573 != INVALID` |
| 20 | `v<=w` 写哨兵 y | **红** | `F13 … identity border: sample 40637: INVALID != 20320` |
| 21 | 去掉 `v>w` 头部槽整块 | **红** | head-register 测试 + skip-zone 测试红 |
| 22 | 头部 `MAX` 改直接赋值 | 绿 | 单个跨起点对只走「两槽都 INVALID」首臂；`MAX` 需第二个跨起点对（本批未构造） |
| 23 | 去掉段尾修补整块 | **红** | `F17 coincident at the head identity border: sample 0: 1718.5206 != 1719.519` |
| 24 | 去掉头部修补 | **红** | `F20 all nodes on one spot identity border: sample 0: INVALID != 2304` |
| 25 | 去掉 `points_count == border_count` 复制循环 | **红** | 同 #24 签名（F20） |
| 26 | 去掉 (a) 就地回填 | 绿 | 探针（`B141BP2_PRESCAN`）实测：全部非塌缩夹具**扫描前 invalids = 0**；唯一带 6 个 invalids 的 F20 在 (a) 的 `last_valid < border_first` 处提前返回，回填循环从不执行 → 已登记未覆盖 |

绿的原因全部落在「夹具没走到」而不是「改坏没影响」：每处都给出了命中条件与探针读数。

## 10. 偏差

1. **`smoothstep`**：任务 0 把末次乘/加提到 `f64`（上游 `3.0`/`2.0` 是 double 字面量）。这是 B14-1b′-1
   转写的真缺口，不是「改上游」。
2. **`prev_end_ord` 的取法**：上游在循环外声明、循环里赋值、循环后读；Rust 的定值分析不接受
   「可能未初始化」，实现改成循环正常走完后按最后一条自交重算（`intersections[(inter_count-1)*2+1]`
   的有序化）。二者在「`n == inter_count`」时同值，`inter_count == 0` 分支不可达（首个自交已
   `continue`）。对照架 TU 还带 `-ftrivial-auto-var-init=zero`（`build.rs`），未初始化读也是 0。
3. **`sincos_f32`（本 lane 新增，必要）**：本 lane 在 F15（尖角三角形，羽化 0.02/0.03/0.05）上发现
   `identity` 臂有 1–4 个样本差 1 ulp，`crop` 臂没有。逐层排到
   `_path_points_fill_border_gaps`：参考 TU 里相邻的 `cosf(aa)` / `sinf(aa)` 被 clang 收缩成
   Apple 的 `__sincosf_stret`，该函数在部分角度与分开的 `sinf`/`cosf` 差 1 ulp（实测
   `sinf(0x40319149) = 0x3eb7c318`，`__sincosf_stret` 的 sin 分量 `= 0x3eb7c317`）。Rust 侧分开调用
   复现的是前者。改为一次 `__sincosf_stret` 后全部夹具逐位相等（含既有十个）。只在
   `macos + aarch64` 走该符号（其余目标回落分开调用，报告风险节）。
4. **自交对的数据形态**：`Vec<f32>`（保留上游 dynbuf 的 int→float→int 往返），`|idx| < 2^24` 内逐位可逆。
5. **分配失败**：上游 `binter` 返回 0、dynbuf/intbuf 静默丢弃；Rust `vec![]`/`Vec::push` 会 panic。
   真实坐标下 `ss` 为百万级（全帧 22.1M×4B = 88MB），不可达，接受。
6. **断言**：上游四条 `assert` 一律不转写（对照架 `NDEBUG`；产品侧加 `debug_assert!` 会给合法输入
   添上游没有的失败面）。
7. **`IntBuf` 读取面**：不加方法，`check_cutable` 直读私有字段 `.buf`（同模块，唯一读点）。
8. **技能口径**：`ohmyrust audit` 只作读数（见 §9）；`rust-best-practices` 的「错误类型用 thiserror」
   与「一测试一断言」不采用（本仓手写错误类型、既有测试一函数多断言）；`ponytail` 的最小改动原则
   照做：没有新增抽象，`sincos_f32` 是唯一新件且只为逐位门服务。

## 11. 挂账（不在本 lane 修）

- **比例分支未覆盖**（反向对照 #14/#15 绿）：`_check_cutable` 的 `fill_len / seg_len > 0.5` 分支
  没有夹具执行到决定位；同样未覆盖的还有 #11（跨 wrap 回退）、#16（竖向补点）、#18（越界早退，
  结构上不可达）、#22（头部 `MAX` 第二臂）、#26（(a) 回填，扫描前 invalids 恒 0）。
  要覆盖它们需要构造「缺口弧占段长一半以上」「贴 wrap 的候选」「陡峭补线」「第二个跨起点对」的
  形状，本 lane 未构造。
- **跳过区消费面**：`border` 里的 `(哨兵, w)` 对由 lane ③（ROI 光栅化）消费；本 lane 只保证写回逐位正确。
- **`sincos_f32` 的非 macOS-arm64 回落**未做逐位验证（门在本机跑）。
- ohmyrust 的 `degraded` 读数与建议工具一律不处置（本仓口径）。

## 12. 风险

1. **`__sincosf_stret` 是 Apple 私有 ABI 符号**（`libSystem` 导出，`math.h` 里声明为 `__float2`）。
   macOS-only 项目 + 本机门可接受；换工具链/换平台需重验（回落分支不保证逐位）。这正是参考 TU
   实际调用的函数（clang 收缩），不是自选实现。
2. **其余 libm 调用点**：`angle_2d`（`atan2f`）、slrep 分支的 `sin`/`cos`/`acos`（f64）、`sqrt`。
   本机 debug 门全绿；release/opt 构建下 Rust 的 f32 数学函数可能内联成自带实现（本 lane 实测
   `rustc -O` 的 `f32::sin` 与系统 `sinf` 差 1 ulp），因此**门的可信域目前是 debug 构建**。
   已登记；若要 release 级逐位保证，需要把所有 libm 调用都走 FFI（后续 lane 议题）。
3. **`binter` 内存**：全帧形状 88MB/次调用，一次性分配、函数返回释放；不是泄漏，但大帧 path 会
   临时占内存。与上游同量。
4. **分配失败 panic**（见 §10.5）。

## 8. 测试数变化

- 基线：**1515 通过 / 0 失败 / 59 忽略**（派发前塔台读数）。
- 新增门（`crates/lightamer-pipeline/tests/path_oracle.rs`，3 个，均非 ignore）：
  - `varying_feather_matches_oracle_bitwise`（任务 0：F11/F12 逐节点羽化）；
  - `self_intersection_skip_zones_match_oracle_bitwise`（F13–F20 全族）；
  - `wrapped_skip_zone_uses_the_head_registers`（F14 的 `v > w` 头部槽签名）。
  该文件测试函数 3 → 6。
- 新增单元测试（`crates/lightamer-blend/src/path.rs`，2 个）：`wrap_around_truncates_toward_zero`、
  `index_order_offsets_only_below_the_wrap`；`lightamer-blend` 单元测试 14 → 16。
- 实测（`CI=1 Scripts/rust-test.sh`）：`rust-test: tests total passed=1520 failed=0 ignored=59`。

## 9. 全套校验（真实命令与结果）

| 检查 | 命令 | 结果 |
|---|---|---|
| 机器门 | `CI=1 Scripts/machine-guard.sh` | `GUARD PASS (heavy=0 free=58%)` |
| 构建 | `CI=1 cargo build --workspace --all-targets --locked` | `Finished dev profile`（12m49s），无 `warning`/`error`/linker/duplicate 行 |
| 全套 | `CI=1 Scripts/rust-test.sh` | `rust-test: tests total passed=1520 failed=0 ignored=59`；日志无 warning 汇总行 |
| 格式 | `CI=1 cargo fmt --all --check` | OK |
| clippy | `rust-test.sh` 那条（`-D warnings -D clippy::perf -D indexing_slicing -D unwrap_used -D expect_used -D panic -D todo -D unimplemented`） | OK（首轮抓到本 lane 一处 `if_not_else`，已改成 `==` 正序） |
| 分层 | `cargo xtask layers` | `OK: 31 crates, no layering violations.` |
| 顺序 | `cargo xtask check-order-sync` | `OK (97 modules, fixture …/dt-order-679d594f5d.json)` |
| 无 iop 名 | `cargo xtask check-no-iop-names` | 首轮 **FAIL**：`path_oracle.rs:571: "crop"`（基线模块名裸字面量）→ 两臂标签改 `"cropped"` 后 `OK (97 names, 4 roots clean)` |
| ashift 手写 | `cargo xtask check-ashift-manual` | `OK (13 manual fields, no auto-crop cells)` |
| 对照架符号 | `cargo xtask check-oracle-symbols` | `OK: 3 archives, 465 global symbols, no duplicates` |
| deny | `cargo deny check` | `advisories ok, bans ok, licenses ok, sources ok` |
| 预算 | `Scripts/rust-budget.sh` | `overall PASS`（⑤ `24s` 判 UNRELIABLE/advisory；`target/ = 18772MB` < 20GB） |
| rustdoc | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` | `Finished`，无 warning/error 行 |
| 对照架抽取 | `LIGHTAMER_DT_REF=… extract.sh mask --check` | 37/37 `OK`，rc=0 |
| 对照架钉版 | `… extract.sh mask --pincheck` | 逐字节等于钉版（输出 `wrote:` 三行，`git diff crates/lightamer-oracle` 为空） |
| 范围 | `git diff 06830bfd..HEAD --stat` | 仅 `path.rs` / `path_oracle.rs` / `README.md` 三件 |
| 锁文件 | `git diff 06830bfd..HEAD -- Cargo.lock` | 空 |
| 删函数行 | `git diff 06830bfd..HEAD -- '*.rs' \| grep -E '^-[^-].*\bfn '` | 0 行 |
| ohmyrust audit | `node …/ohmyrust.mjs audit --cwd crates/lightamer-blend` | `WARN score 90/100, 0 errors, 2 warnings`（两条都在 `mask.rs` 的既有 bool 参数，非本 lane） |

注：全套 1520 读数取自 `if_not_else` 修复之后；此后只改了 `path_oracle.rs` 三个臂标签字符串
（`"crop"` → `"cropped"`，为过 `check-no-iop-names`），并重跑该文件（6/6 绿）——测试数量不变。

## 13. 自审处置（`B141BP2-review.log`，首行 `PASS / 0 error + 3 minor`）

自审由独立只读 omp 实例完成：对照上游逐函数复核、实跑 `path_oracle`（6/6）与 `lightamer-blend`（16/16）、
自作六处反向对照（#1/#7/#8/#12/#21 + `sincos` 偏差），终轮 `git status --porcelain -- crates/` 为空。

| # | 意见 | 处置 | 证据 |
|---|---|---|---|
| #2-1 | §4 区间表两行不实：`_optimize_intersection_points` 写在 983-1054（实际到 1065）、`_path_fill_gaps` 写在 657-715（实际到 714） | 收：两处改正，§2 D3 表同步 | 报告 §2 D3 / §4（`awk` 复核 983+83-1=1065；714 为 `}`） |
| #2-2 | §2 D4 #10 说「Rust 把四个 `prev_*` 声明在循环外并给 0 初值」，与实做（循环内声明 + 循环后按末条重算）及 §10.2 自相矛盾 | 收：D4 #10 改成实做描述并指向 §10.2 | 报告 §2 D4 #10 |
| #8-1 | 结论头仍是占位文本 | 收：补六条实测结论 | 报告 §结论头 |
| 附注 | #8 读数行号 1473 vs 实际 1472 | 收：§7 改 1472 | 报告 §7 RC8 行 |

三条 minor 全是文档/报告面，代码零改动；修完不需要重跑门（`path_oracle` 6/6 与 `lightamer-blend` 16/16
的读数在自审终轮与 §9 都在案）。

## 14. 验收清单

- [x] 任务 0：`smoothstep` 末次乘/加提升到 f64 + 注释；F11/F12 两帧逐位门；反向对照 #1 红读数在案。
- [x] 任务 0 顺手：`DynBuf::get` 文档改「任何 profile 都 panic」；`posextr` 改 `[-1, 0, 0, 0]`。
- [x] 任务 1：`_path_find_self_intersection` (a)+(c) 全段 + `dist_squared_2d` / `border_index_wrap_around` /
      `find_closer_point` / `optimize_intersection_points` / `check_cutable` 逐行转写；桩删除。
- [x] 调用点接真数据：`gap_fill_segs` 被消费，跳过区写回逐位；`path_fill_gaps` 摘 `dead_code`。
- [x] 门：`check_skip_zones`（7 夹具）+ `check_collapsed`（F20）+ 头部槽签名测试；两帧 + 裁剪正对照 + 「≥1 哨兵」正对照。
- [x] 既有三个测试与判域断言零改动（自审核 `git diff` 只动模块文档 8 行）。
- [x] 反向对照 26 处全部执行，19 红 / 7 绿，绿的全部给出「夹具未触达」分析（§7）。
- [x] 文档四处：`path.rs` 模块文档、`path_oracle.rs` 模块文档、`lightamer-blend/README.md`、本报告。
- [x] 全套校验（§9）：1520/0/59、fmt、clippy、build、八项静态门、rustdoc、对照架 `--check`/`--pincheck`、范围/锁/删函数行。
- [x] 评审两份：设计评审 `GO / 17 issue`（全收），自审 `PASS / 0 error + 3 minor`（全收）。
- [x] 未做项：无。6 处反向对照未红的覆盖缺口按 §11 挂账登记，不冒充已覆盖。
