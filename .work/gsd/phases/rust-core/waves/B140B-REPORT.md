# B14-0b 报告：XMP 按条带 blend blob + 三档不透明度整链门 + 引擎路门 + 演示

> 结论头：设计评审 `GO / 10 issue`（`B140B-design-review.log`，10 条全 minor，§2 处置全闭合）；实现未动。

## 0 实测读数（`apps/lightamer-cli/tests/b140b_probe.rs`，`#[ignore]`，22 MP DNG）

- 起跑：`Scripts/machine-guard.sh` GUARD PASS（heavy=0），`memory_pressure` 58%（≥55% 线），swap 11.5 GB（22 MP 只看空闲，61 MP 才看 swap）。
- (a) 基线收 XMP：两次渲染 exit 0，stderr 无 `can't open XMP`，有 blend 行。
- (b) 日志（两次逐字相同结构）：
  - `blend without form … exposure … (0/0) 5760x3840 sc=1.0000 same; IOP_CS_NONE, BLEND_CS_NONE`
  - 前一行 `process … exposure … IOP_CS_RGB`。即：显示 RGB 工作空间原地混合，无转换（与 B14-0 模型一致）。
- (c) mask_mode 1 vs 17：blend 行逐字相同（都是 `without form`）；输出字节不等——基线 PNG 容器带非确定性块，
  故探针已改为像素级比对（`cmp::read_png` 采样相等断言）；像素 rerun 待内存窗（51% 不足，见 §7）。
- 机制注记（读码，非推演）：mask 1 在读入时就地迁成 17（`migrate_legacy.c:1080` `_migrate_to_uniform`，
  `blend.c:3101`），两条渲染都走 17 的 `fill 1.0 × opacity` 路（`blend.c:1018/1157-1175`，`mode_drawn` 含 FLEXI，
  `may_render_group` 对空组真，`mask_combine=NORM_EXCL` 取 1.0），像素应相等；rerun 确认即落定。

## 1 设计（Q1–Q5；实读为准，行号塔台读数）

实读：`blend.h:31/131-183/187-236`、`blend.c:41-64/1018/1104-1110/1157-1242/3043-3111`、
`migrate_legacy.c:560-600/1080-1120`、`exif.cc:4071-4135/4395-4412`、`blend_blob.c:21-47` @ `0217b5f1d5`；
本仓 `xmp.rs:1-26/654-699`、`develop_probe.rs:31-62/131-195/482-551`、`main.rs:752-850`、
`develop.rs:263-371`、`blend_tu.c` 全文、`build.rs:25-60/533-548`、`curves_chain_gate.rs:562-642/696-730`。

### Q1 XMP 写口（`apps/lightamer-cli/src/xmp.rs`，只加不改）

- `BlendParams { pub mask_mode: u32, pub opacity: f32 }` + `uniform(opacity)`（mask_mode=1）+
  `encode_le()`（420 字节，下表；其余取 `_default_blendop_params`，`blend.c:41-64`）+
  `BLENDOP_VERSION_V15: u32 = 15`（`blend.h:31`）。
- `BlendEntry<'a> { encoder, blend: Option<BlendParams> }` + `emit_xmp_with_blends()`；
  `emit_xmp` 原样保留、把条目包成 `blend: None` 后委托（输出逐字节不变，旧 golden 即证据）。
- 有 blend 的条目写 `blendop_version="15"` + `hex_lower(blob)`（读入侧 hex 即裸解码，
  `exif.cc:4071-4135`，`gz` 前缀才走压缩）；无 blend 的原样（v10 + 压缩默认 blob）。420 字节阈值（>100）是写端惯例，
  读入无长度上限（B10-2 已证）。
- 字段偏移（`blend.h:187-236` 手算，Q3 翻钉）：0 mask_mode u32 / 4 blend_cst i32=0 / 8 blend_mode u32=`NORMAL2 0x18` /
  12 blend_parameter f32=0 / 16 opacity f32 / 20 mask_combine u32=0 / 24 mask_id i32=0 / 28 blendif u32=0 /
  32 feathering_radius 0 / 36 feathering_guide u32=5 / 40 blur 0 / 44 contrast 0 / 48 brightness 0 / 52 details 0 /
  56 feather_version 1 / 60 mask_lock 0 / 64 blend_mask_id i32=0 / 68 blendif_parameters[64] 每通道 `{0,0,1,1}` /
  324 boost[16] 全 0 / 388 raster_mask_source 20 零 / 408 raster_mask_instance 0 / 412 raster_mask_id i32=-1 /
  416 raster_mask_invert i32=0；合计 420，无填充（`dt_mask_id_t=i32`，`dt_dev_operation_t=char[20]`，`gboolean=int`）。

### Q2 探针选项（管线/引擎/设置模型零改动，只填 B14-0 已有的口）

- `--exposure <EV>`（新增；`f32` 有限，否则 `Failure::Usage`）：`ExposureParams` 手动档（`manual_plus_1ev` 同形，
  曝光取 EV），`chain()` 在 `flip` 后、`crop` 前插入 exposure 节点（上游序 21，`dt-order` 在册）。
- `--blend <模块>:<不透明度>`（新增，可重复）：`MOD` 非空 + `OP` 经 `f64` 有限且 0..=100，否则 `Usage`；
  记 `ProbeRequest.blends: Vec<(String, f64)>`。
- `run()` 内应用：按名找节点（无此节点 → 类型化 `Error`）；`lookup(id)` 无描述或 flags 无 `BLEND` → 类型化 `Error`；
  否则 `node.blend = BlendSettings::checked(op)`（`checked` 永不失败，CLI 已验域）。
- `ProbeRequest` 加 `exposure: Option<ExposureParams>` + `blends` 两个字段；既有字面量约 20 处机械补
  `exposure: None, blends: Vec::new()`（行为零变，全套常跑即证据）。HELP + `apps/lightamer-cli/README.md` 探针行追加。

### Q3 对照架（纯追加；新 case `blend_params`）

- 片段 5 行（起止大括号配过）：`blend.h:31-31`（版本行）/ `:131-183`（blendif 枚举，SIZE=16）/
  `:187-236`（结构体）/ `darktable.h:202-202`（`dt_mask_id_t`）/ `settings.h:40-40`（`dt_dev_operation_t`）。
- TU `csrc/blend_params_tu.c`：shim（`gboolean=int` 已有）+ 依赖序 include +
  `_Static_assert(sizeof == 420)` + 23 个 `_Static_assert(offsetof == …)`（Q1 表）+
  `oracle_blend_params_size()` + `oracle_blend_params_layout()`（24 槽：sizeof + 23 偏移）。
- `build.rs` 登记（`VERBATIM_TUS` +1，`UPSTREAM_SOURCES` +5，rerun 循环自动带）+ `lib.rs` 两个 `probe_*` +
  `README` 与 `MANIFEST` 纯追加；守卫行数以 `--check` 为准。
- Rust 门（`xmp.rs` tests，快测）：`blend_blob_layout_matches_the_verbatim_tu`（长度 420 + 24 槽逐项相等）；
  `g11_matches_golden_byte_for_byte`（下条）；`blend_params_round_trip`（`#[cfg(test)]` 按 Q1 偏移读回
  mask_mode/opacity/全零区/pattern 区逐项等）。

### Q4 门

- 整链门 `apps/lightamer-cli/tests/blend_gate.rs`（`#[ignore]`，release，22 MP DNG，体例照 `curves_chain_gate`）：
  exposure(+1EV) × {0,50,100} 三档 + tonecurve(`tonecurve_rgb_linked`，Lab 缩放往返路）× {0,50,100} 三档。
  XMP 单条目带 blend（Q1 新函数）；探针 `--exposure/--tonecurve + --blend` 等值；每档 = 四硬门
  （16 位/RGB/同尺寸、`mean_lsb < 1.0`、`in_tol > 0.9999`、通道均值差 < 1/255）+ ±1 最佳偏移搜索（期望 (0,0)，
  非零则 WARNING + 报告）+ prefs 前后对 + notices 空 + 链序断言。六档各三遍。
### Q1 修订（评审 #4/#5）

- `emit_xmp` 调新函数（旧行为逐位保留）；全套旧 golden（g1–g10）回归必跑，原样绿为门；新 g11 专断新分支。
- TU include 序照 `blend_tu.c`（shim→类型片段→结构片段）；shim `typedef int gboolean;` 逐字复用，加
  `_Static_assert(sizeof(gboolean) == 4)`；manifest 预期 384+5=389（`--check` 对账）。

### Q2 修订（评审 #1/#2/#3）

- churn 精确清单：`ProbeRequest {` 共 23 处（main 1 + ashift_gate 5 + develop_gate 3 + flip_crop_gate 4 +
  lens_gate 3 + rgblevels_gate 2 + curves_chain/curves_engine/default/rgbcurve/tonecurve 各 1），
  机械补两字段；`chain()` 保持 positional（B11-2 先例），直调点（ashift/crop/curve/lens_demo + develop_probe
  自测）同批由编译器 E0063 消号。
- `checked(f64) -> Result<Self, BlendError>`（B14-0 签名）；`run()` 内 `map_err` 为探针 `Error`；
  `--blend` 重复同 MOD 取末胜（文档化）；multi 恒 0（探针链无多实例，按 id 匹配）。
- `blend-demo` 走 `run()`/`ProbeRequest`（不直调 `chain()`），`--blend` 通路演示全覆盖。

### Q4 修订（评审 #6/#7/#8）

- 尺寸谓词 `==`（几何保持）；coverage≥0.99 保留；61 MP 缺席（本批只做 22 MP，任务书红线 9）。
  渲染量：六档×3 遍×2（ours+基线）=36 + 判别 4 + 引擎 2 = 42 次 22 MP。
- 判别力断言方向：两对皆须过四硬门（与 drop-one 相反，相等即过）；tonecurve 取
  `curves_chain_gate.rs:123-138` 的 `tonecurve_rgb_linked`（Lab 路，B14-0 `mod.rs:133-137` 在册）。
- 引擎路门断言分层：尺寸等 → 字节等；写腿统一 `develop_probe::write_rgb16_png`。

### Q5 修订（评审 #9）

- 汇总行字段：`variant {w}x{h} mean={m} mad_vs_0={d}`（curve-demo 口径，展示不设门）；产物落仓库外（B10 裁决复述）。
- 外壳 `Scripts/rust-b14-blend-demo.sh`（照 `rust-b10-ashift-demo.sh`：guard → release 跑 → 列文件断尺寸）。
- 文档（纯追加）：`docs/ORACLE-BASELINE.md` 加一节「混合对照面」；`fixtures/oracle/README.md` 登记布局表 + g11 行；
  `apps/lightamer-cli/README.md` 加 `--exposure/--blend` 探针行 + `blend-demo` 行。

### 评审 #10（GO 条件）

- 实现第一步：在内存窗内重跑 (c) 像素级比对；相等则进六档门，不等则停线回审
  （备选分支：XMP blob 改写 `mask_mode=17` 直供）。

## 2 评审意见 → 处置

`B140B-design-review.log` 首行 `GO / 10 issue`，编号 1:1（正文为单行结论 + 10 条编号段落）：

| # | 意见要点 | 处置 |
|---|---|---|
| 1 | churn 数量 23 非约 20；`chain()` 直调点未列 | 收：Q2 修订列精确清单 + E0063 消号；`chain()` 保持 positional |
| 2 | `checked` 签名矛盾；重复 MOD/multi/错误型未定 | 收：签名沿 B14-0；`run()` 内 `map_err`；末胜文档化；multi 恒 0 |
| 3 | 演示直调 `chain()` 则 `--blend` 零覆盖 | 收：`blend-demo` 走 `run()`/`ProbeRequest`，写死 |
| 4 | 委托成立条件 + 旧 golden 回归未显式要求 | 收：Q1 修订补委托 + g1–g10 回归门 |
| 5 | shim/include 清单 + `gboolean` 宽度 + manifest 行数 | 收：Q1 修订补齐；manifest 预期 389 |
| 6 | 判别断言方向未写；变体出处未引 | 收：Q4 修订补方向（两对皆过门）+ 引 `curves_chain_gate:123-138` |
| 7 | 尺寸谓词/coverage/61MP/成本未定 | 收：Q4 修订（`==` + coverage 保留 + 无 61MP + 42 次估算） |
| 8 | 引擎写腿/尺寸/编码三处无引证 | 收：分层断言 + 统一写腿 |
| 9 | 汇总行口径与容差未写死 | 收：Q5 修订（展示不设门） |
| 10 | (c) 像素 rerun 未做，GO 条件 | 收：实现第一步即 rerun；不等则停线（备选 17 直供） |
