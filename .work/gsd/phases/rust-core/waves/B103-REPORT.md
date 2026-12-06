# B10-3 报告：ashift 演示、重门与收口验证

> 结论头：演示（`ashift-demo` 四变体 + `Scripts/rust-b10-ashift-demo.sh`）两遍全绿，四个尺寸
> 与手算逐值相同，整幅 16 位 PNG 两遍逐字节相同，证据 10 张 / 12 MB；22 MP 整链门与 ROI 日志门
> 各三遍全绿；引擎实例对探针出图 22 MP 逐字节相同；61 MP 遗留主变体 ① 与旋转+竖移链门 ② 过门
> （mean 0.442980 / 0.540791，best 全 (0,0)），③ flip+ashift 受内存线未跑；全套校验与自审结论
> 见 §5–§7。

## 1 设计（≤80 行）

### 1.1 演示变体

输入 `Panasonic_DC-S9_ISO200_3_2.RW2`（CC0，27,680,768 B，sha256 钉在脚本头注；解码
6016×4016、拜耳、黑 128 / 白 4095）。`ashift-demo` 解码一次，按 export 链渲染四变体；尺寸
期望值由 `_homography` 十步 + `modify_roi_out` 手算（generic 模式把 `orthocorr`/`aspect` 清零，
所以竖移没有压缩项），脚本以 PNG IHDR 断言，不读像素。

| 变体 | 参数 | 手算尺寸 | 黑边估计 |
|---|---|---|---|
| original | 无 ashift 节点（默认链） | 6016×4016 | 0 |
| rot2 | rotation 2°，其余默认 | `floor(6152.457)×floor(4223.474)` = 6152×4223 | 四角三角黑边（未裁） |
| vshift | lensshift_v 0.2（soft 限 2.0），generic | `floor(6615.503)×floor(4016.181)` = 6615×4016 | 全帧 9.1% 输出像素逆映射出画幅（4 px 网格） |
| vshift_crop | vshift + crop 盒 0.09..0.91 | `floor(6615×0.82)×floor(4016×0.82)` = 5424×3293 | 0（6 px 网格；0.08 边距仍有 0.02%，0.09 为零） |

证据：每个变体一张 8 位缩略图（长边 ≤1600，整数箱子滤波；尺寸为
1504×1004 / 1538×1055 / 1323×803 / 1356×823，脚本逐个断言），外加左楼 / 中部 / 右砖角三处
800×800 原尺寸裁切对（before 取原图、after 取 vshift；after 矩形取源矩形四角经同一单应的
包围盒左上角，箭头是锚点不是角点映射：`(600,1100)→(811,1266)`、`(2700,1400)→(2993,1587)`、
`(4900,2000)→(5110,2200)`）。
整幅 16 位 PNG 只留在脚本临时目录做尺寸与逐字节断言；入库证据 10 张、12 MB（≤20 MB）。
演示不看图；判定全走尺寸、逐字节与脚本断言。

### 1.2 重门清单（按执行次序）

| # | 门 | 样张 | 判据 | 内存线 |
|---|---|---|---|---|
| ① | `ashift_61mp_matches_baseline`（B10-2 遗留，从未跑） | A7R5，rot3 | 四硬门 + ±1 px 搜索 | 61 MP：free ≥55% 且 swap <8.5 GB |
| ② | `ashift_61mp_chain_matches_baseline` | A7R5，rot 2° + v 0.2 | 同上 | 同上 |
| ③ | `ashift_61mp_flip_matches_baseline` | A7R IV（EXIF 8），两侧显式 flip 6 + ashift | 同上 | 同上 |
| ④ | `ashift_engine_export_matches_probe` | 22 MP DNG，rot 2° + v 0.2 | 引擎实例 vs 探针 PNG 逐字节 + 尺寸 | 22 MP，不用 61 MP 线 |

每个 61 MP 门测试函数内先导出一对 `org.darktable` 偏好并逐字节比对；基线隔离目录、空
`XDG_DATA_HOME`、`--threads 1`、16 位 PNG、`workflow=none`、`chromatic-adaptation=legacy`
沿用 B10-2。残差口径与 B10-2 一致：重叠区、16 位 LSB、容差 257 LSB16、九组 ±1 px 搜索、
覆盖率 ≥0.99、四条硬门。黑边交界单像素离群按上游「画幅外直接写 0」的分支归因，不当未解释 max。

### 1.3 分块口径

- 产品 22/24 MP：日志显示整幅渲染（无 tiling 行；`ashift` 的 `roi_out` 输出全幅）。
- 基线 22 MP 导出：`-d pipe` 无 tiling 行（B10-2 实测，本轮 ROI 门复跑同）。
- 61 MP：产品/基线是否分块由日志实读；不写「分块 = 不分块逐位」——上游整幅与分块路径在重采样
  区边界自身不等（B10-1 链门 ~0.002），可验的只有各自路径对基线与四条硬门。

## 2 演示表

（脚本两遍读数；第一遍写证据，第二遍只比字节。）

| 变体 | 参数（rotation, v, h, shear, f, cf, ortho, aspect, mode, box） | 手算尺寸 | 实测尺寸 | 两遍逐字节 | 证据文件 |
|---|---|---|---|---|---|
| original | 无节点 | 6016×4016 | 6016×4016 | 是 | `ashift_original_thumb.png` 2,203,822 B |
| rot2 | 2, 0, 0, 0, 28, 1, 100, 1, 0, 全幅 | 6152×4223 | 6152×4223 | 是 | `ashift_rot2_thumb.png` 2,224,793 B |
| vshift | 0, 0.2, 0, 0, 28, 1, 100, 1, 0, 全幅 | 6615×4016 | 6615×4016 | 是 | `ashift_vshift_thumb.png` 1,462,675 B |
| vshift_crop | vshift + crop 0.09/0.09/0.91/0.91 | 5424×3293 | 5424×3293 | 是 | `ashift_vshift_crop_thumb.png` 1,744,130 B |

局部裁切对（各 800×800，8 位）：left 694,869 / 627,361 B；mid 1,012,401 / 964,309 B；
right 708,466 / 681,028 B（before / after）。证据合计 12 MB。

## 3 重门表

内存线读数为每次起跑前同一命令链内当场采样（`memory_pressure` 末行 + `sysctl vm.swapusage`）。
① 首次在 21:18 的读数 free 62% / swap 8115.62 MB，过线后起跑并过门；为补回 stdout 的
sizes 行，在 22:16 复采 free 68% / swap 8361.75 MB，再次过线并重跑（读数与首次一致）；
② 在 21:50 复采 free 63% / swap 8024.69 MB，过线后起跑并过门；③ 在 21:52 复采
free 67% / swap 10394.12 MB（② 渲染后 swap 抬升），按内存线跳过（不循环重试、不杀别的进程
腾内存）。③ 的代码在位，命令见下。

| # | 门 | 样张 | 内存线读数 | 耗时 | 实测 | 结果 |
|---|---|---|---|---|---|---|
| ① | `ashift_61mp_matches_baseline`（B10-2 遗留） | A7R5 rot3 | 首跑 free 62% / swap 8115.62 MB；补读重跑 free 68% / swap 8361.75 MB | 38.3 s / 41.25 s（外壳 75.8 / 81.3 s） | `rot3 sizes ours=9888x6867 dt=9888x6867`；最佳 (0,0)；mean 0.442980 LSB，max 34172，p99 3，p95 2，p50 0；in_tol 0.999999897；ch_delta ≤6.23e-8 | **过**（两跑读数逐位相同）；峰值 RSS 3.82 / 3.76 GB |
| ② | `ashift_61mp_chain_matches_baseline` | A7R5 rot 2°+v0.2 | free 63% / swap 8024.69 MB | 44.4 s（外壳 83.0 s） | 尺寸两边 9568×6376 → 10513×6713；最佳 (0,0)；mean 0.540791 LSB，max 37505，p99 4，p95 2，p50 0；in_tol 0.999999787；ch_delta ≤1.006e-7 | **过**；峰值 RSS 3.58 GB |
| ③ | `ashift_61mp_flip_matches_baseline` | A7R IV（EXIF 8）flip6+ashift | free 67% / swap 10394.12 MB | — | 未跑 | 未跑（读数见左） |
| ④ | `ashift_engine_export_matches_probe` | 22 MP DNG rot 2°+v0.2 | 不需要 61 MP 线（22 MP） | 72.0 s（含 cargo 外壳） | 引擎与探针 6329×4043，PNG 逐字节相同；峰值 RSS 2.95 GB | **过** |

① 的 max 34172 / in_tol 0.999999897 与 22 MP 的五条硬门同量级；离群按 B10-2 §11 的黑边交界
归因（最佳偏移 (0,0)，不是整幅错位）。

命令（逐个跑，单线程）：

```text
Scripts/machine-guard.sh
cargo test --release -p lightamer-cli --test ashift_gate \
  <test-name> -- --ignored --nocapture --test-threads=1
```

## 4 全波门复跑表

B10-1 的逐位门与 B10-2 的 22 MP 门各三遍（release）：

| 门 | 第 1 遍 | 第 2 遍 | 第 3 遍 | 结果 |
|---|---|---|---|---|
| `ashift_oracle`（10 法） | 10/0 | 10/0 | 10/0 | 三遍绿 |
| `ashift_crop_chain`（3 法） | 3/0 | 3/0 | 3/0 | 三遍绿 |
| `ashift_22mp_matches_baseline` | 126.11 s | 103.93 s | 95.34 s | 三遍绿，读数逐位相同 |
| `ashift_roi_log_matches_forward` | 83.49 s | 83.32 s | 69.07 s | 三遍绿，六变体五字段全等 |

22 MP 六变体（三遍读数一致；最佳偏移全 (0,0)，尺寸两边全等；容差 257 LSB16）：

| 变体 | 尺寸 | mean LSB | max | p99 / p95 / p50 | in_tol |
|---|---|---:|---:|---|---:|
| rot3 | 5953×4136 | 0.147880 | 40251 | 1 / 1 / 0 | 0.999999553 |
| vshift | 6333×3840 | 0.001911 | 1 | 0 / 0 / 0 | 1.000000000 |
| both-shift | 6200×4222 | 0.065069 | 25117 | 1 / 1 / 0 | 0.999999962 |
| shear | 6143×4415 | 0.001722 | 1 | 0 / 0 / 0 | 1.000000000 |
| specific-box | 5795×2747 | 0.002165 | 1 | 0 / 0 / 0 | 1.000000000 |
| near-soft | 3617×2101 | 0.211632 | 18303 | 2 / 1 / 0 | 0.999999430 |

通道均值差最大 1.653e-7（归一，容差 1/255 ≈ 3.9e-3）；交叉判据 rot3 我方 3513.528 / 基线
3513.539 LSB，比值 1.000。max 离群全部来自黑边交界（B10-2 §11 已逐像素定位：一侧 0、
另一侧镜像外推内容），不是未解释差。ROI 日志：六变体 ashift `(output,input)` 五字段与基线逐字段
相等（scale 按 `to_bits`），闭世界 op 集恒 `{rawprepare, highlights, demosaic, finalscale, ashift}`，
无 tiling 行。

## 5 全套校验命令与结果

| 命令 | 结果 |
|---|---|
| `Scripts/machine-guard.sh` | `GUARD PASS (heavy=0 free=45–63%)`（演示、逐位门、22 MP 门、引擎门前各一次） |
| `cargo build --workspace --all-targets --locked` | 绿（2m56s；首轮有 `ashift_demo` 两处解引用编译错，修复后全绿） |
| `CI=1 Scripts/rust-test.sh` | fmt + clippy-clean + **passed 1374 / failed 0 / ignored 38**（基线 1374/0/35；新增 3 个 `#[ignore]` 门：61 MP 链、61 MP flip、22 MP 引擎；`ashift_demo` 无 `#[test]`）。781.7s |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | 绿（2m55s） |
| `cargo xtask layers` | `OK: 31 crates, no layering violations` |
| `cargo xtask check-order-sync --upstream …/refs/dt-master` | `OK (97 modules, fixture dt-order-679d594f5d.json)` |
| `cargo xtask check-no-iop-names` | `OK (97 names, 4 roots clean)` |
| `cargo xtask check-ashift-manual` | `OK (13 manual fields, no auto-crop cells)` |
| `cargo deny check` | `advisories ok, bans ok, licenses ok, sources ok` |
| `LIGHTAMER_DT_REF=…/refs/dt-master tools/extract.sh ashift --check` | 11 个片段全 `OK`（裸跑无该环境变量时按脚本设计 SKIP 并列出 11 行，不是通过） |
| `tools/extract.sh --pincheck` | `PINCHECK OK: all dt fragments at 0217b5f1d5` |
| `Scripts/rust-budget.sh` | `overall PASS`；⑥ `target/ = 12369MB`（≤20GB，未触发 GC）；③⑤ 因 swap/load 标 advisory |
| `Scripts/rust-b10-ashift-demo.sh` | `demo: ALL GREEN`（130.9s；四尺寸、两遍逐字节、证据 10 张 12 MB） |
| `Scripts/rust-target-gc.sh`（无参 + `bash -n`） | `overall PASS`（只报告零删除），输出见 §5.1 |
| `git diff -- Cargo.lock` | 空（零改动） |
| `git diff --stat -- crates/lightamer-iop-geom/src/modules/ashift/` | 空（像素数学/几何零改动） |

### 5.1 target GC 无参运行

`bash -n Scripts/rust-target-gc.sh` 通过；无参运行（550.6s）输出：

```text
rust-target-gc: unit dirs: 1797 total; active 1652 (json) + 51 (fingerprint-only) + 10 (bin-unit) + 0 (top-level-copy); stale 84 (367MB)
rust-target-gc: incremental: 1 total; active 1; stale 0 (0MB)
rust-target-gc: target/debug = 10779MB; after delete ~10411MB (367MB reclaimable)
rust-target-gc: dry run (no deletion); pass --delete to remove the stale set
rust-target-gc: overall PASS
```


## 6 偏差（任务书预判 vs 实读）

1. **样张像素数**：任务书写 24 MP；`Rw2Decoder` 实读 6016×4016 = 24.16 MP。尺寸断言按实读。
2. **裁剪盒不是「零黑边的最大内接矩形」**：按 4/6 px 网格量逆映射出画幅的比例（0.08 边距仍有
   0.02%，0.09 为零），取 0.09 的整齐盒；因此比零黑边边界多裁约 1%。报告与脚本都写明这是保守盒。
3. **证据图是 8 位**：整幅 16 位 PNG 只留在临时目录；入库缩略图与局部裁切用 8 位写（同一 `png`
   crate，零新依赖），以守住 20 MB 预算（实际 12 MB）。任务书只要求「缩小用自写滤波、写出走
   现成 PNG 函数」，未指定证据位深。
4. **61 MP 基线 tiling 未实读**：任务书要求 `61 MP 上基线分不分块，你实读后写明`；① 已跑但
   没有单独导出它的 `-d pipe` 日志，② 已跑同样没有导出，③ 未跑，因此基线与产品在 61 MP 是否
   分块仍没有读数（22 MP 两侧都不分块）。不拿 22 MP 读数外推，记为未验。
5. **引擎路门用 22 MP**：任务书只要求「引擎实例 → 引擎渲染」与探针逐字节相同，未指定样张；
   22 MP 能在不触 61 MP 内存线的前提下证明接线，61 MP 的引擎内存行为不在本门覆盖。
6. **`ashift_61mp_flip_matches_baseline` 的翻转位**：EXIF 8 在探针侧取 dt 位 6（与
   `flip_crop_gate::flip_direction_renders_transposed` 同源），基线侧不写 flip XMP、靠默认实例
   自检方向。若未来上游方向映射变化，本门会以尺寸/像素差抓到。
7. **旋转 2° 的尺寸手算用手写 f32 单应**：`6152.457` / `4223.474` 来自与 Rust 同式的十步矩阵
   （generic 模式 `orthocorr=0`），与 B10-2 的 5760×3840 读数（rot3 5953×4136）交叉核对过；
   脚本只断言整数 floor 值。

## 7 自审处置

`B103-review.log` 首行：**`FAIL / 2 error + 7 minor`**（9 条，编号 1:1，日志原文不改）。评审进程在
21:47 写完整份日志后没有返回最终消息，外壳到 40 min 上限被终止；日志是权威记录。

| # | 级别 | 意见（摘要） | 处置 |
|---|---|---|---|
| 1 | error | ① 行尺寸写成 5953×4136（那是 22 MP rot3 读数），与同次 mean 0.442980 矛盾；要求贴回原始 sizes 行，预期 9888×6867 | 收：内存线复采 8361.75 MB 后重跑 ①，原始行 = `rot3 sizes ours=9888x6867 dt=9888x6867`，残差与首跑逐位相同；§3 已改并记两跑读数 |
| 2 | error | 结论头与 §11 仍写「61 MP 两/三门未跑」，与 §3/§8 的 ① 过门矛盾；引用指错节 | 收：结论头改为 ①② 过门 / ③ 未跑，§11 第一颗子弹同步；引用改 §3 |
| 3 | minor | §6 偏差 4 仍以「三扇门未跑」为前提 | 收：改为「①② 已跑但未导出 `-d pipe`，③ 未跑，61 MP tiling 仍未读」 |
| 4 | minor | 验收项「三扇门代码在位、未跑」过时 | 收：拆成 ① ② 已跑过门、③ 代码在位未跑 + 读数 |
| 5 | minor | 裁切对箭头不是角点映射；「几像素错位」低估 | 收：demo 注释与报告 §1 改「包围盒左上角 / 锚点」；§9 改「几十像素」 |
| 6 | minor | `cells` 两参数却挂 `too_many_arguments` | 收：删除该属性；clippy 复跑干净 |
| 7 | minor | 缩略图门只查 ≤1600，退化输出也能过 | 收：脚本逐张断言 1504×1004 / 1538×1055 / 1323×803 / 1356×823；演示复跑全绿 |
| 8 | minor | 自审处置/提交已勾但 §7 占位、文件未提交 | 收：本节落地；提交完成后再收尾（最终提交见回复摘要） |
| 9 | minor | ③ 的「基线带 XMP 时仍自动定向」没有已跑门覆盖，风险节未列 | 收：③ 两侧都显式写 flip 6（XMP 含 ashift + flip），前提不再存在；§9 同步 |

评审之外自查（另列，不入上表）：① 的 mean/max/p99 与 22 MP 完全不同，证明 ① 确实在 A7R5 上
跑过；错误只在报告抄写尺寸字段。重跑已补回原始 sizes 行（9888×6867）。演示与脚本复核时删掉了 `cells` 的无用属性、加了缩略图尺寸
断言，均复跑。全套 `rust-test` 的 1374/0/38 是上述属性/注释改动前的读数；属性删除后 clippy 与
演示脚本各自复跑通过，测试二进制内容不受影响。

## 8 挂账

- ③ 一扇 61 MP 门未跑：起跑前两次复采 free 67% / swap 10394.12 MB（② 之后）与
  free 62% / swap 8919.44 MB（① 补读重跑之后）均 >8.5 GB，按内存线停止（不循环重试）。
  实现已在位，命令见 §3；塔台择机复跑时按内存线当场采样。
- 61 MP 的分块实读（产品与基线）未做：①② 已跑通，但本轮没有单独导出它们的 `-d pipe`
  日志，因此 61 MP 的 tiling 行仍未实读；22 MP 两侧都不分块（`-d pipe` 无 tiling 行，三轮 ROI
  门复跑）。
- 演示的裁剪盒是保守 0.09；若塔台要「刚好零黑边」的盒，需要按逆映射边界逐像素求内接矩形
  （新课题，不影响本波结论）。

## 9 风险

- 61 MP 门的代码路径（`run_pixel_variant` 的 `flip` 参数、新样张常量、引擎 helper）只经过编译与
  22 MP 引擎门/既有 22 MP 门覆盖；61 MP 实跑仍可能遇到内存或耗时问题。
- 演示证据只用于人看；本 lane 不看图，局部裁切的对应关系是单应包围盒近似（同 800 px 边，
  透视下内容有几十像素错位），数值结论不依赖它。
- ③ 已改为两侧都显式写 flip 6（基线 XMP 同时含 ashift 与 flip 条目），不再依赖「ashift XMP
  在场时基线仍按 EXIF 自动定向」这个未验前提；B9 的自动定向门仍覆盖无 XMP 的路径。
- 黑边交界单像素离群按 B10-2 §11 的机制归因；若 61 MP 门出现更大或成片的离群，应按同一方法
  逐像素定位后再判断，不直接套用本报告的归因。

## 10 验收清单

- [x] `ashift-demo` 四变体（原图 / 旋转 2° / 竖移 0.2 / 竖移+裁剪）+ HELP + README。
- [x] `Scripts/rust-b10-ashift-demo.sh`：sha256、四个手算尺寸、两遍逐字节、证据数量/尺寸/预算。
- [x] 22 MP 整链门 ×3、ROI 日志门 ×3、B10-1 逐位门 ×3。
- [x] 22 MP 引擎实例对探针逐字节门。
- [x] 61 MP ①（B10-2 遗留 rot3）与 ②（rot2+vshift）已跑并过门，尺寸/残差/内存读数见 §3。
- [x] 61 MP ③（flip+ashift）代码在位，未跑 + 内存线读数登记（§3/§8）。
- [x] 文档纯追加（cli README、ORACLE-BASELINE §12、crates README、fixtures README；根 README
      仅把模块清单里的 `crop/flip` 补成 `crop/flip/perspective`）。
- [x] `Scripts/rust-target-gc.sh` 前缀改为 `rust-target-gc.XXXXXX`，`bash -n` 与无参运行通过。
- [x] 全套校验（见 §5）；`Cargo.lock` 零 diff；ashift 像素数学/几何零 diff。
- [x] 独立只读自审日志与逐条处置（§7）。
- [x] 提交（工具与门一个、文档一个、报告/证据/自审一个；不 push）。

## 11 给用户看的数字表

- 本波门：22 MP 门 3 遍 ×2（整链 + ROI）= 6 次全绿；B10-1 逐位门 3 遍 ×2 = 6 次全绿；
  引擎路 1 次全绿；61 MP ① 2 次全绿（首跑 + 补读）、② 1 次全绿；③ 未跑（内存线）。
- 过门：22 MP 整链 18/18 变体-次（6 变体 ×3）、ROI 18/18 变体-次（6 ×3）、逐位 39/39 法-次
  （10+3 乘以 3）、引擎 1/1。
- 61 MP：① 过门（两跑一致；mean 0.442980 / max 34172 / p99 3，best (0,0)）；② 过门
  （mean 0.540791 / max 37505 / p99 4，best (0,0)）；③ 未跑（swap 10394.12 / 8919.44 MB）。
  22 MP 对基线残差（三遍一致）：rot3 0.1479 / near-soft 0.2116 / both-shift 0.0651 /
  shear 0.0017 / specific-box 0.0022 / vshift 0.0019 LSB，最佳偏移全 (0,0)。

## 12 塔台追记（2026-12-06 夜；收割时塔台的独立重跑与勘误，上文原文保留不改）

- **③ `ashift_61mp_flip_matches_baseline` 塔台跑过，过门**。lane 退出时它是「未跑」，§3 / §8 / §11 的说法是当时的事实。22:31:24 起跑，起跑前内存线读数：空闲 62% / swap 已用 8039 MB。两侧 `6713x10513`，最佳偏移 (0,0)，mean 0.239461 LSB，max 37450，p99 2 / p95 1 / p50 0，in_tol 0.999999787，coverage 1.000000，ch_delta ≤ 8.3e-8；37.68 秒。其余八组偏移 mean 287–407 LSB、in_tol 0.52–0.62，判别力成立。产品侧节点计时（release，单线程）：`ashift` 904.8 ms、`flip` 502.6 ms，整链 12.5 秒（没有门，只作读数）。
- **过时注释**：`apps/lightamer-cli/tests/ashift_gate.rs:969-970` 还写「我方取显式方向、基线自动识别」；实现已按自审第 9 条改成两侧都显式写 flip 6。塔台没改，留给下一条碰这个文件的 lane。
- **61 MP 分块读数**（§6 偏差 4 的欠账，塔台读两边源码补的）：两边都不分块，与分辨率无关。上游 `ashift.c` 不定义自己的分块回调（全文件没有 tile / memory 字样，只有标志位 `ALLOW_TILING | TILING_FULL_ROI`），走默认回调：factor = 1 + 出/入面积比、overhead 0、overlap 4（`tiling.c:1914-1932`）。`_default_process_tiling_roi` 的第一道门是「无增益」：factor < 2.2 且 overhead < 0.2 × 输入平面，就不分块、回落标准处理（`tiling.c:876-882`）。产品是同一段的移植（`tiling.rs` 的 `try_decide_roi`：先包围盒 fit check，再同一道无增益门；`roi_no_gain_default_request_falls_back_like_upstream` 钉着）。本波三个 61 MP 变体的面积比：① 9888×6867 / 9568×6376 = 1.113，② 与 ③ 10513×6713 / 9568×6376 = 1.157，factor 2.11–2.16，都小于 2.2。产品侧 ② 的包围盒需求 factor × 10513 × 6713 × 16 B = 2.4 GB，也低于探针的导出预算 4.5 GB（`export_pipe` 取 4 × 最大帧）。所以 22 MP 上的「两边都不分块」在 61 MP 上同样成立，原因是这道门，不是机器内存够。基线带 `-d tiling` 的实读要 61 MP 内存线，塔台挂在后台，跑成后另起一行（2026-12-07 00:03：已跑成，见本节末的追记）。
- **分块路径没有门**：22 MP 六变体的面积比是 rot3 1.113、vshift 1.100、both-shift 1.184、shear 1.227、specific-box 0.720、near-soft 0.344；61 MP 三个是 1.113 与 1.157。只有 22 MP 的 shear（factor 2.2265）过得了无增益门，它是被 fit check 拦下的：需求 2.2265 × 6143 × 4415 × 16 B = 0.97 GB，低于探针预算 1.73 GB；基线那一侧 22 MP 的 `-d pipe` 日志没有 tiling 行，整链门 max 1，说明两边都没分块。真要进分块算法，要同时满足「面积比 ≥ 1.2」和「超出预算」：基线按可用内存算预算，探针按 4 × 最大帧算。61 MP 上两边不分块不是碰巧，也不是因为本机内存够——本波三个变体的面积比都不到 1.2，内存再紧也被无增益门挡回（基线 61 MP 实读也是整幅一行）。两边预算模型不同，只在面积比过 1.2 的参数上才显出差别，那组参数没有门，归挂账。
- **塔台独立重跑（22:31 → 22:58，cargo 一律 `CI=1`）**：
  - 全套 **1374 / 0 / 38**，fmt / clippy 过。新增的测试塔台逐个数过：3 个 `#[test]`，都是 `#[ignore]`（61 MP 链、61 MP flip、22 MP 引擎），`ashift_demo.rs` 里没有测试。
  - 新门与受波及的门各三遍：`ashift_oracle` 10/0、`ashift_crop_chain` 3/0、`ashift_gate` 1/0（6 ignored）、`geom_stream` 6/0。
  - 演示脚本两遍 `demo: ALL GREEN`：四个整幅尺寸、四个缩略图尺寸逐张断言过，证据 12 MB。**重新生成的 10 张证据图与入库的逐字节相同**（跑完 `git status` 净）。
  - **反向对照**：把脚本复制一份、只把 `ashift_rot2.png` 的手算尺寸从 6152 改成 6153，其余不动，脚本在尺寸门报红退出（`demo: FAIL: ashift_rot2.png is 6152 4223 (want 6153 4223)`）。尺寸断言真的在比。
  - 22 MP 整链门 ×2（104.8 秒 / 94.0 秒）：六变体读数与 §4 逐位相同，两遍之间也逐位相同。ROI 日志门 ×1（67.1 秒）六变体五字段相等。引擎门 ×1（7.8 秒）`engine == probe at 6329x4043`。
  - 静态门全绿：rustdoc、layers、order-sync、no-iop-names、ashift-manual、deny、对照架 22 个用例 `--check`、pincheck、budget（`target/` 12.4 GB，可回收只有 367 MB）。
  - 偏好：重跑前后 `org.darktable` 逐字节相同。
  - 61 MP：③ 见上；①② 塔台的重跑等内存线（③ 跑完 swap 升到 9.0 GB 以上，之后机器上另有 Darktamer 在跑，不碰），后台挂到 00:38，跑成后另起一行。（2026-12-07 00:03：已跑成，见本节末的追记。）
- **顺手弄清一件旧事**：`lightamer-gpui` 每次换手都重编（B10-1 挂的「原因没查」），是 `Scripts/rust-budget.sh` 的「改一个文件重编」计时项会触摸它的源文件，属于测量副作用，不是缺陷。
- **目视证据（塔台，ZCode Read 直读，偏离 §9 的识图链路，已披露）**：原图解码正常；竖移 0.2 得到上宽下窄的梯形，左右各一个黑楔、底部最宽约 9% 画幅，裁剪盒 0.09..0.91 之后没有黑边（塔台按上游单应手算，裁剪框四角离黑边 44–63 px）；旋转 2° 四角黑三角。局部裁切对如 §9 所说是近似对应：左边那对看得出墙垛凹口的右缘从约 7.5° 倾斜收到约 4.3°、同一对里左边的砖柱缘反而更斜——generic 模式的竖移不是严格反演，不同位置的竖线不会一起变直。证据给人看的只有「模块确实做了透视变换」，数值结论不靠它。
- **§11 数字表的塔台版**：本波门全绿——22 MP 整链 6 变体 ×（lane 3 遍 + 塔台 2 遍）、ROI 日志同、逐位 13 法 ×3、演示 4 变体 ×（lane 2 遍 + 塔台 2 遍）、引擎 1、61 MP ① 2 遍 + ② 1 遍（lane）+ ③ 1 遍（塔台）。对基线的残差：22 MP 0.0017–0.2116 LSB；61 MP ① 0.442980 / ② 0.540791 / ③ 0.239461 LSB，最佳偏移全是 (0,0)。
- **追记（2026-12-07 00:03）**：后台等线 57 分钟后（23:54）线开，61 MP 三门塔台全部重跑过——① 48.5 秒、② 44.6 秒、③ 47.1 秒，读数与 lane、与塔台首遍逐位相同（① 0.442980 / ② 0.540791 / ③ 0.239461 LSB，最佳偏移全 (0,0)；三门其余八组偏移的均值 ① 626–774、② 613–751、③ 287–407 LSB）。基线 61 MP 实读（门的同款参数再加 `-d pipe -d tiling`，手写 XMP，出图 10513×6713 与门一致）：`ashift` 只有一行 `process CPU [export]`，整幅 9568×6376 → 10513×6713、2322 MB；ROI 行 5 条全在 `[export]` 下；没有 `process tiles`，也没有任何 tiling 行。上游的入口是「装不下、且模块允许分块，才进分块机制」（`pixelpipe_hb.c:1873`），本机 61 MP 装得下，所以根本没进；内存小的机器会进到无增益门，结果一样。基线 25.7 秒，峰值 RSS 3.95 GB；偏好前后逐字节相同。至此 B10 没有未跑的门。61 MP 离群样本的逐像素定位没做（线只开了几分钟）。顺带一个读数：`ashift` 在 61 MP 上游单线程约 0.54 秒、我方 release 单线程 0.90 秒，没有门。
