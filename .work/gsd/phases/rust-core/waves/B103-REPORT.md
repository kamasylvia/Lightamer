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
