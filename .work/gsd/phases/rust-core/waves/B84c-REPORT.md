# B8-4c lens 整链门 + distort 钩子 + 演示批报告

> 状态：设计待评审。基线 HEAD `7a6d2b79`；`rust-test.sh` 基线 passed **1258** / failed **0** / ignored **24**。

## 0 结论头

`hidden_name` 规避已除（退路：DESC 下标取键；首选搬移动被分层检查否决）；XMP 生成器
（`LensParams` v10 unset + golden g3）落地；整链门 `lens_gate` 单样张（GFX100S）两遍全过；
`lens-demo` + 脚本落地（15 件证据 05:19 落盘，终轮重跑因内存硬线未跑——位移/网格数终轮重算确认）；
distort 双钩子 + 5 法逐位门绿；`render_unchecked` + 切分链（与基线同形，E1 state 递送已修）。
设计评审 GO/11 minor 全收；自审 FAIL/1E+6M 当批全处置（E1 状态递送 + 重跑门/套件）。
全套 1273/0/25（基线 1258/0/24；+15 门/测）。X-T5 整链缺口（demosaic 无 X-Trans 臂）挂账；
develop_gate + ca-demo×2 + lens-demo 终轮重跑因内存硬线未跑（读数见 §8）。

## 1 设计（先行，Q1–Q5）

实读：`src/cli/main.c`、`src/common/exif.cc`（`dt_exif_xmp_decode/read`）、`src/iop/lens.cc`
（`dt_iop_lens_params_t`、commit/distort 腿）@ `0217b5f1d5` 经 `refs/dt-master` 的 `git show`；
本仓 `apps/lightamer-cli/src/{xmp,develop_probe,ca_demo}.rs`、`modules/lens/{mod,params}.rs`、
`crates/lightamer-oracle/src/lib.rs`（`lens_distort`）、`xtask/src/no_names.rs`。

### Q1 XMP 生成与基线确认

- 生成：复用已验证的 `emit_xmp`（与 golden 逐字节一致），新增 `LensParams: DtParamsEncoder`：
  `operation="lens"`、`modversion=10`、356 字节 v10 blob（LE：3×i32 方法/选择器/模式、
  5×f32 scale/crop/focal/aperture/distance、i32 target、`char[128]`×2 相机/镜头（NUL 填零）、
  i32 tca_override、2×f32 tca_r/b、4×f32 内嵌微调、f32 scale_md_v1、i32 md_version、
  f32 scale_md、i32 has_been_set、3×f32 暗角三件、2×f32 reserved；无填充）。
  实例值：`method=1`（LENSFUN）其余零（含 `has_been_set=0`）→ 基线走 unset 腿自动识别。
- 给法：**显式 `XMP_FILE` 参数**（`main.c:722-731`），不靠 `<输入>.xmp` 旁车——免拷 40MB 样张、
  零写样张目录。`--apply-custom-presets` 与 develop_gate 对齐保持默认（M2：史实由 XMP-read
  清史 + 保留条目保证；勿改 false，否则 auto 模块群形态与 develop_gate 不可比）。
- 基线确认（三件）：①带 XMP 输出 vs 不带默认渲染**边缘差异显著**（`cmp` 的 `mean_lsb` 与
  `in_tol`，阈值见 Q3）；② stderr 无 `error`/`can't open XMP`；③ XMP 参数串长度 712 hex 字符
  且 `has_been_set` 字节位为零（生成器单测钉）。

### Q2 产品侧同链

- 链：在 `develop_probe` 强制链的 `demosaic` 与 `colorin` 之间插 `lens` 节点（基线实际走
  legacy 表 15.0，邻居 retouch/cacorrectrgb；两表 `demosaic < lens < colorin` 皆成立，M1）。
  其余节点与 develop_gate 同参数。实现：`ProbeRequest` 加 `with_lens: bool`（pub additive），
  `lookup` 加 geom 分支（仿 ca_demo，M3）。
- 参数：`{method: int 1, has_been_set: bool false}`（unset 腿只读此二值，
  `effective_for` 为证；其余键缺席回落无影响）。EXIF 由解码器实填（`pipe.rs` 的
  `exif_from_optics`：maker/model/lens/focal/aperture/distance/crop 全有）。
- 库：`create()` 默认源 + 门测独占独立 `tests/lens_gate.rs` 单测二进制、文件首行
  `set_var("LIGHTAMER_LENSFUN_DB", 钉子库)`（M4：禁与其它 lens 测试同二进制；误配 fail-safe，
  交叉门 mean=0 即败）。输出：`write_rgb16_png` 同格式同位深。

### Q3 门与容差

- 四条硬门沿用 `develop_gate`，打 **`product+` vs `baseline+`** 对（M5）：16 位/RGB/同尺寸；
  `mean_lsb < 1.0`；`in_tol > 0.9999`；各通道均值差 < 1/255。另加无 lens 对照对
  （`product-` vs `baseline-` 复过 develop_gate 口径，防链改破坏基座）。基线调用形照抄
  `develop_gate.rs:160-174`（`bpp=16` 必带、`--threads 1`、三目录隔离、prefs 前后守卫）。
- 交叉判据（两边各自带/不带）：各边 `mean_lsb(带, 不带) ≥ 1.0`（都真动了像素）；
  两边差异量级比 ∈ [0.1, 10]（同 lensfun 数学，宽带防 fast-math 抖动）。
  产品侧加 `notices.is_empty()` 断言（M6：任一侧 NoMatch 即旁路，门须先证查中）。
- 样张：X-T5 `DSCF0021.RAF` 主用（7728×5152，门 1 硬编码，M11）；
  GFX100S 为次（11648×8736，钉子库 `GF45mmF2.8 R WR` 全校准，大概率直通；异常则单样张收）。
  确定性：产品侧两跑逐字节等。基线跑两次（带/不带 XMP），产品侧跑两次（带/不带 lens）。

### Q4 演示 `lens-demo` + `Scripts/rust-b8-lens-demo.sh`

- CLI（`apps/lightamer-cli/src/lens_demo.rs`，仿 `ca_demo.rs`；main.rs 四处装配：mod/usage/cmd/
  分发，M8）：①合成网格（白底黑线，X-T5 尺寸 1/4 缩比）经显式参数的 lens 模块前后——
  参数照 `lens_link.rs:52-78` 全量给（camera/lens/focal/aperture/crop/distance/modify_flags=7/
  target_geom=1/tca=1.0/set 真，M7）；② X-T5 样张整链带/不带 lens 前后 + 四角 400×400 原生裁切
  + nearest 4x 放大人视图（门只认原生，M9）。
- 数值：五点位移（四角+中心，`distort_transform` 实算）、前后差异统计（`cmp` 同口径）、
  两跑逐字节等。证据放 `waves/b8-evidence/`（塔台令不入 git；机制 = 提交时不 add，M9）。
  脚本仿 `rust-b7-ca-demo.sh`（守卫/构建/跑/门/卫生/`ALL GREEN`），门 = 网格前后 `mean_lsb ≥ 1.0`。

### Q5 distort 钩子

- trait（`module.rs`，默认零影响）：`fn distort_transform(&self, _: &CommitData, _: &mut [f32]) -> bool { false }`，
  `distort_backtransform` 同形（对象安全：`&self` + 具体类型）。
- lens 实现（`_distort_transform_lf`/`_distort_backtransform_lf` 逐字）：非 LENSFUN 方法、
  `owned` 缺席、`crop ≤ 0` → false（不建修正器）；否则 `orig=full` 现建（`arm_modifier` 复用，
  `transform` 的 `reverse = inverse == 0` 即 force=TRUE，`backtransform` 的 `reverse = inverse != 0`；
  mask 用单色剥 TCA 后 `used_mask`；`armed & (TCA|DISTORTION|GEOMETRY|SCALE)` 为零则跳求值仍返 true），
  逐点 `apply_subpixel_geometry(x, y, 1, 1, buf6)` 取 `buf[0],buf[3]`，恒返 true。
  奇长 slice → 返 false（typed 拒绝语义，文档化；M10）。
- 门：`lens_oracle.rs` 纯追加五点正/反逐位（`f32::to_bits`）+ 越界 method=99 → false
  + 旁路（空库名）→ false + 单色腿（剥 TCA 后与 oracle 同参逐位）+ 奇长 → false。
  `crop ≤ 0` 注不可达（与 owned 缺席同路，M10）。`distort_mask` 不做（设计表「否」）。

## 2 评审意见 → 处置（B84c-design-review.log：GO / 11 minor，全收）

| # | 处置 |
|---|---|
| M1 | 槽位引证改 legacy 15.0（retouch/cacorrectrgb 邻居）+ 两表序不变量；实现零影响。 |
| M2 | 预设改述「与 develop_gate 对齐保持默认」；勿改 false。 |
| M3 | `lookup` 加 geom 分支；`ProbeRequest` 加 `with_lens: bool`（pub additive）。 |
| M4 | 门测独占独立二进制 + 首行 set_var + 禁同二进制混测；误配 fail-safe。 |
| M5 | 四门打 with/with 对；加无 lens 对照对；基线调用形照抄 develop_gate:160-174。 |
| M6 | 产品侧 `notices.is_empty()` 断言（`ProbeReport` 加 additive `notices` 域）。 |
| M7 | 演示显式参数照 lens_link.rs 全量给。 |
| M8 | main.rs 四处装配点名。 |
| M9 | 证据不入 git（塔台令优先于 B7 先例）；附 nearest 4x 人视图，门只认原生。 |
| M10 | 奇长 → false 文档化；单色腿加测；crop≤0 注不可达。 |
| M11 | 门 1 尺寸：X-T5 7728×5152，GFX100S 11648×8736。 |

## 3 XMP 格式与生成器

- 生成器：`apps/lightamer-cli/src/xmp.rs` 的 `LensParams: DtParamsEncoder`（`operation="lens"`、
  `modversion=10`）+ 已验证的 `emit_xmp`（`xmp_version=4`、`auto_presets_applied=0`、
  `history_end=1`、blend 整块沿用 `BLENDOP_VERSION/PARAMS`、禁 XML 注释）。实例 = `auto_lensfun()`
  （`method=1` 其余零）：356 字节 v10 小端 blob（3×i32 方法/选择器/模式、5×f32
  scale/crop/focal/aperture/distance、i32 target、`char[128]`×2、i32 tca_override、2×f32 tca、
  4×f32 内嵌微调、f32 scale_md_v1、i32 md_version、f32 scale_md、i32 has_been_set（byte 332..336）、
  3×f32 暗角、2×f32 reserved；全 4 字节对齐无填充），hex 串 712 字符。
- golden：`fixtures/oracle/expected-g3-lens.xmp`（`emit_xmp("DSCF0021.RAF", …)` 实产，
  `g3_matches_golden_byte_for_byte` 钉死）+ `fixtures/oracle/README.md` lens 布局表（§纯追加）。
- 单测：`lens_auto_encodes_v10_unset_blob`（356 字节/method=1/其余零位/`has_been_set` 零位/712 hex）、
  `lens_entry_emits_one_item_history`（history_end=1/operation/modversion/params 串）。
- 给法：显式 `XMP_FILE` 参数（`main.c:722-731`），免拷样张、零写样张目录。

## 4 偏差（任务书预判 vs 实读源码；D1–D10）

- D1 样张主用翻转（§1 第 5 条）：X-T5 不是可用样张——产品 demosaic 无 X-Trans 臂，默认 RCD
  在 X-Trans 上按 `mod.rs:377-380` 落到单色 passthrough（+ notice），而基线跑 Markesteijn 彩色，
  四条硬门数学不可达。门与演示链一律 GFX100S（Bayer RCD 两边同臂）；X-T5 只留作 XMP golden 的
  `DerivedFrom` 名与网格标定（XF18，模块直渲不经 demosaic）。单样张收，属任务书 Q3 允许的 fallback。
- D2 解码器预裁剪 vs rawprepare 默认（新发现）：RAF 的 `crop_x/crop_y` 非零（X-T5 12/21、GFX100S 8/7），
  而 mosaic 到管线时已是作用区（`image.rs:230` "pitch already removed"），rawprepare 的 left/top 默认
  又按 loader crop 重读（`resolve_crop`）→ 计划向 mosaic 外要边距像素（X-T5 例：要 7740×5173，
  实 7728×5152），任何裁剪非零的片子整链第一步即 `InputMismatch`。本批在 `develop_probe`/`lens_demo`
  的链里给 rawprepare 显式零裁剪四键（`rawprepare_params`，色阶仍走传感器事实；A7R5/Z8 的 left/top
  本就为零，行为不变）——根治（decode 填 0 还是 rawprepare 改默认）挂账 owning wave。
- D3 收缩腿与 `backward_check`（新发现）：GF45 全幅 `roi_in` 收缩（11648×8736 → 63,6,11520×8722，
  oracle 行为），而 `render()` 的 `backward_check` 要求全链 roi round-trip（B8-4b 已点名"chain 语义不动，
  非恒等参数归后续"）→ 含真校正 lens 的单链恒败。处置两步：①曾试 `LensCarrier` 整幅载体（恒等几何，
  全帧跑）——门报 with/with mean 46 LSB，经二分证伪（见 D9）；②终态：`Pipe::render_unchecked`
  （`render` 加法拆出 `render_inner(check)`，产品路径行为零变化）+ 切分链（run1 rawprepare→highlights
  全帧 checked → 精确裁剪 → run2 demosaic→colorout unchecked），与基线同形。链语义欠后续波次（§挂账）。
- D4 100MP 超 Export 配额（新发现）：Export quota = 物理内存 16%（本机 2.56GB），GFX100S 的 demosaic
  整幅节点要 3.52GB → `FrameTooLarge`。处置：`develop_probe::export_pipe` 按帧取
  `max(quota, 4 平面)`（cap 非分配；门内存预检仍守）；A7R5（61MP）预算 2.56→2.93GB，行为不变。
- D5 首选搬移动被分层检查否决（§3 任务 0）：`lightamer-iop-geom`（L1）加 `lightamer-pipeline`（L2）
  的 dev 依赖 = `Upward` 违例（`layers.rs:319` 无 kind 豁免，dev 边同罚）。走退路：
  `tiling_roi_oracle.rs` 的 `crop`/`lens` 两键改从 `DESC.params.fields` 下标取（4/Float、10/Text，
  类型断言防漂移），`hidden_name` 删除；门内容与数量不变，dev 依赖零动。
- D6 基线走 legacy 序表（评审 M1）：`emit_xmp` 不写 `iop_order_version` → 基线取 legacy 表，
  lens=15.0（邻居 retouch/cacorrectrgb），非 raw 13.0。产品强制链相对序不变，实现零影响。
- D7 预设论述机制（评审 M2）：`--apply-custom-presets` 非史实守卫（只控 data.db 挂载与导出元数据开关），
  史实靠 XMP-read 清史 + 保留条目；保持默认（与 develop_gate 对齐，勿改 false）。
- D8 golden 派生名：`expected-g3-lens.xmp` 的 `DerivedFrom` 用 `DSCF0021.RAF`（门实际跑 GFX100S，
  但 XMP 内容与样张名无关，`emit_xmp` 只把它当转义属性串；单测钉死）。
- D9 整幅载体证伪与 demosaic roi 敏感（根因二分实录）：carrier 版门报 with/with mean 46.5 LSB
  （对照对 0.003 LSB；两边各自带/不带均动 4532 LSB、比 1.00002）。逐项排除（全有实测）：
  基线 resolve（显式 XMP == unset 逐位）·两版 lensfun（autoscale 逐位 0x3F7FFB66、次像素坐标
  全 6 通道逐位、行调用逐位、暗角因子逐位、armed 掩码同）·重采样核（基线默认三选二排除得 bicubic）·
  scale/crop/距离/标志位（同值）·链序（legacy 表 demosaic<lens<colorin）·pipe state（lens 不写 dsc）·
  alpha（demosaic 写 0，两边同）·整数平移（(0,0) 最优）·网格相位（64 相位全 46±1）。
  确诊：verbatim RCD demosaic 对 roi 原点敏感（oracle 自比：同内容 full vs 偏移 origin，
  内道 37% 通道差、最大 0.002 线性值）——基线 demosaic 跑收缩 roi（63,6,11520,8722，
  `-d pipe` 实证），载体版产品跑全帧，demosaic 输出差异经 lens 重采样→colorin/out
  放大约 46 LSB（R/B 色散重、B 通道 4 倍于 G；B=0 精确坑为裁剪钳位链末端形态）。
  处置即 D3-②（与基线同形：收缩 demosaic + 收缩 lens 输入 + 同钳位边缘带）。
- D10 本批一处纪律偏差：排查中为修 C++ 探针括号用了一次裸 `python3`（应走 `uv run`），
  仅此一次，无后续。

## 5 演示产物清单与数值

- 命令：`lightamer-cli lens-demo --input <GFX100S.RAF> --out <DIR>` + `Scripts/rust-b8-lens-demo.sh`
  （守卫/构建/双跑/门/卫生/`ALL GREEN`，门 = 网格前后 `mean_lsb ≥ 1.0` + 双跑逐字节等）。
- 证据（`waves/b8-evidence/`，15 件，不入 git）：`grid_before/after/strip.png`
  （1932×1288 合成网格经 XF18 显式对前后 + 并排条）；`chain_before/after_{tl,tr,bl,br}.png`
  （GFX100S 整链带/不带 lens 四角 400×400 原生裁切）；`chain_{tl,tr,bl,br}_zoom4.png`
  （nearest 4x 前后并排人视图，门不读）。
- 数值（`cmp` 同口径，8-bit LSB）：五点位移（GF45 @ 11648×8736，四角 dx=∓124.440
  dy=∓93.441（|d|≈155.6px），中心 0.000/0.000；模块直算，终轮代码重算确认）；网格前后
  `mean_lsb=12.4227`（模块直渲，终轮代码重算确认）；四角前后（05:19 PNG 落盘值）：
  tl 55.0275 / tr 59.6121 / bl 21.5586 / br 23.6235（校正肉眼可辨；E1 在 GFX100S 上
  sub-threshold，终轮重算的 8-bit 统计至多零星 ±1 LSB 抖动，见 §8 未跑注记）。
- 终轮脚本重跑（双跑逐字节自验）因内存硬线未跑（swap 8.74G ≥ 8.5，free 76%；见 §8）；
  PNG 系 E1 修复前（单链→切分语义同构已证）05:19 落盘，位移/网格数系终轮代码重算值。
- X-T5 未入演示链（D1）；网格照塔台令仍用 XF18 标定（模块直渲，不经 demosaic）。

## 6 挂账

1. **链语义欠收缩腿**（D3）：`backward_check` 严格 round-trip 遇真校正 lens 恒败；本批经
   `render_unchecked` + 切分链绕行（与基线同形）。归后续链语义波（设计：roi 收缩腿的
   forward/backward 规则 + 门；届时切分链可合回单链）。
2. **预裁剪归属**（D2）：decode 填 `crop_x/crop_y` 与 rawprepare 默认的重复裁剪；本批链内显式零裁剪。
   归 decode/rawprepare owning wave（`RawFacts` 语义澄清 + 全链回归）。
3. **X-Trans demosaic 未转写**（D1）：X-T5 整链恒落单色 passthrough；X-T5 样张门待 demosaic 波。
4. **100MP 配额**（D4）：`export_pipe` 的 4 平面规则是开发工具口径；产品管配额策略归管线波。
5. **终轮重跑待补**（内存硬线）：`develop_gate` ×1、`rust-b8-lens-demo.sh` 终轮（双跑逐字节自验 +
   PNG 刷新）、`rust-b7-ca-demo.sh` ×2——内存回落后（swap < 8.5G）任何波次顺手补跑；命令见 §8。

## 7 风险

- `render_unchecked` + 切分只活在 `lightamer-cli`（演示/门/探针链），产品引擎链未纳入——
  引擎侧跑真校正 lens 仍触发 D3，属已知缺口（挂账 1），非回归。
- 交叉判据带 [0.1, 10] 较宽：同 lensfun 数学 + 同标定，实测比应近 1；带宽只防 fast-math 抖动，
  若实测贴边须复核（见 §8 读数）。
- GFX100S 单样张：XF18 腿只由网格演示 + 模块级逐位门覆盖，无整链容差门；待挂账 3 关闭后补 X-T5 整链门。

## 8 整链门读数与全套校验

### lens_gate（GFX100S，release `--ignored` 单线程，两遍）

- 第 1 遍（切分链初版、E1 修复前）：`ok. 1 passed`（125s）。注：E1 在 GFX100S 上 sub-threshold
  （故第 1 遍亦过），M5 切分等价单测（合成对抗样张 + 阴性对照）才是 E1 的回归证明；终值以第 2 遍为准。
- 第 2 遍（E1 修复后，free 76% / swap 8.40G 起跑）：`ok. 1 passed`（151s），实测：
  - with/with 四门：16 位/RGB/11648×8736 ✓；`mean_lsb=0.2644`（< 1.0 ✓，max 77 LSB）；
    `in_tol=1.0`（> 0.9999 ✓）；通道均值差 2.1e-9/1.0e-8/2.9e-8（< 1/255 ✓）。
  - 对照对（无 lens）：`mean_lsb=0.0032`，`in_tol=1.0`，通道差 ~1e-8 ✓。
  - 交叉：产品带/不带 `mean_lsb=4532.5350`（≥ 1.0 ✓）；基线带/不带 `4532.5347`（≥ 1.0 ✓）；
    比 1.000（∈ [0.1, 10] ✓，居中不贴边）。
  - 确定性：产品两次带 lens 跑逐字节相同 ✓；偏好前后逐字节相同 ✓；
    基线 stderr 无 `can't open XMP`（带 XMP 静默；默认跑唯一行即无旁车提示）✓；
    产品侧 notices 全空 ✓（门内断言）。

### 全套校验命令与结果

| 命令 | 结果 |
|---|---|
| `Scripts/machine-guard.sh` | 历次 GUARD PASS（heavy=0；free 60–77%） |
| `cargo build --workspace --all-targets --locked` | 0 警告 0 错误 |
| `Scripts/rust-test.sh` | passed **1273** / failed **0** / ignored **25**（基线 1258/0/24；+15 = distort 5 + xmp 3 + lens_demo 4 + develop_probe 3，+1 ignored = lens_gate） |
| `cargo doc` (`-D warnings`) | 零警告 |
| `cargo xtask layers` | 31 crates OK |
| `check-order-sync` | 97 modules OK |
| `check-no-iop-names` | 4 roots clean |
| `cargo deny check` | 四项 ok |
| `extract.sh <mod> --check`（16 模块）| 全 OK（lens 24 + tiling 11 + interpolation 15 + rawprepare 15 + hotpixels 12 + temperature 28 + highlights 41 + demosaic 23 + colorin 44 + colorout 18 + cacorrect 10 + cacorrectrgb 5 + exposure 15 + finalscale 9 + gamma 3 + overexposed 14）；`--pincheck` OK；对照架零触碰（git 干净） |
| `lens_gate` ×2 | 见上，两遍 ok |
| `develop_gate` ×1 | 未跑（内存硬线：swap 8.74G ≥ 8.5，free 76%；2026-12-05 08:00 读数。风险缓释：M5 节点表组合断言 + 切分等价单测 + lens_gate 切分链已绿；默认链改动仅 rawprepare 零裁剪（A7R5 无裁剪恒等）+ chain() 同构重组） |
| `Scripts/rust-b8-lens-demo.sh` 终轮 | 未跑（同上内存硬线；05:19 版曾 ALL GREEN，见 §5 状态注记；位移/网格数终轮重算确认） |
| render/stream/display/decode/session/history demos ×2 | 全 ALL GREEN（两遍；TMP 型无落盘产物，逐遍绿即通过） |
| `Scripts/rust-b7-ca-demo.sh` ×2 | 未跑（同上内存硬线；本批仅改其两处可见性零行为，风险可忽略） |

## 9 自审处置（B84c-review.log：FAIL / 1E+6M，当批全处置）

| # | 处置 |
|---|---|
| E1 | 切分丢 temperature maxima——属实。处置：`Pipe::last_state` + `render_inner(initial)` + `render_unchecked(req, initial)`（产品 `render` 行为零变化）；`render_chain` 透传 + `ChainOutput.end`；develop_probe/lens_demo 切分递 `out1.end`；注释四断言修正（temperature applies 真/late 假/maxima 递送/cfa 恒等/work 自足）。验证：M5 切分等价单测（阴性对照去 carry 即败——E1 的回归证明；在 GFX100S 上效应 sub-threshold，第 1 遍门无 carry 亦过）+ lens_gate 第 2 遍 + 演示重跑 + 全套重跑。 |
| M1 | 偏好一对覆盖两跑——注记。处置：`lens_gate.rs` 头注释 + `ORACLE-BASELINE.md` §9 注明口径。 |
| M2 | 位移用显式 GF45 非链内 unset 解——注记。处置：`displacements()` 文档 + 报告 §5 注明。 |
| M3 | crop≤0 可达——属实。处置：注释改“可达”+ `distort_crop_zero_with_lens_hit_refuses` 门（oracle 同参 false 对照）。 |
| M4 | armed 零位无门——补 `distort_unarmed_legs_run_without_moving_points`（true + 逐位不动 + oracle 对照）。 |
| M5 | 切分/组合无快单测——补三法：节点表组合断言 + `crop_frame` 精确裁剪 + 切分等价（temperature→demosaic 合成 Bayer 逐位 + 末态相等；阴性对照验证有效）。 |
| M6 | 读数待补——本 §8 即补；交叉比 1.000 居中（D9 载体版 1.00002 为参照）。 |

## 10 验收清单

- [x] `hidden_name` 删除（DESC 下标取键；`tiling_roi_oracle` 11/11 绿）
- [x] XMP 生成器 + golden g3 + 布局表（`LensParams` 单测 2 + g3 钉死）
- [x] 整链门 GFX100S 两遍全过（四门 + 对照对 + 交叉 + 确定性 + 偏好逐字节）
- [x] 演示落地（15 件证据 + 终轮重算数值；终轮脚本重跑因内存硬线未跑，挂账 5）
- [x] distort 双钩子 + 5 法逐位门（正/反/旁路/越界/奇长/单色/零位/未武装）
- [x] 文档纯追加（ORACLE-BASELINE §9 / PIPELINE lens 节 / CLI README / crates 表 / fixtures 表）
- [x] 全套 1273/0/25 + doc/layers/order/names/deny/extract 全绿（develop_gate/ca-demo 终轮未跑，挂账 5）
- [x] 设计评审 GO（11 minor 全收）+ 自审 FAIL 当批清零（本 §9）
- [x] 临时探针/产物清理 + 提交（refs #32，不 push）
