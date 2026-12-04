# B8-2 exposure 批报告（手动曝光 + 去闪烁 + 黑电平 + 整幅统计设施）

> 状态：实现收口 + 全套校验绿，自审中。基线 HEAD `82331d3a`；`rust-test.sh` 基线 passed **1180** → **1201**（+21 新测，0 失败）。

## 0 结论头

整幅统计设施 + `exposure` 转写落地：`prepare_full_stats` 钩子（默认空实现，既有模块零变化）
+ `PipeState` 两发布（rawprepare 一行追加）+ u16 直方图公共件 + exposure 七参数全转写 +
15 行对照片段。9 门逐位绿（含 DNG/61MP 整幅 65536 桶逐桶 + 流式对整幅逐位），全套校验绿，
`develop_gate` 61MP PASS。自审见 §10。红线：冻结六件/持久化/registry fixture 零触碰，
零新依赖，无新 C/C++ 产品代码，引擎不消费。

## 1 设计（先行）

### Q1 直方图数据源：与上游同一份像素

- 上游：`DT_MIPMAP_FULL` 缓冲 = rawspeed 解码输出的 u16 马赛克（未减黑位），uncropped
  stride；ROI = `[crop_x, width−crop_right)×[crop_y, height−crop_bottom)`（`exposure.c:406-421`，
  `imageio_rawspeed.cc:325-341` 的 `getCropOffset/dim/getUncroppedDim`）。
- 我方：`DecodedImage.mosaic` = 同一 rawspeed 源的裁剪后紧凑平面（`rs_fill_info`
  `r->dim/getCropOffset/getUncroppedDim`，`rawspeed_shim.cpp:429-438`），u16→f32 精确（f32
  容纳一切 u16，`pipe.rs:315`），rawprepare 之前未减黑位。像素集 = 上游 ROI 像素集，逐值相等。
- 结论：直方图在我方 = 对整幅输入马赛克平面逐采样分桶，无需 ROI 映射（裁剪已在解码层消化）；
  `pixels` = 平面 `w×h` = 上游裁剪后面积。`black/white` 取 rawprepare 提交值——上游读
  `pipe->dsc.rawprepare.*`（`exposure.c:470-472`），该记录由 rawprepare 的 `output_format`
  逐件发布（`rawprepare.c:293-303`，值在 commit `:848-854` 算出）；我方无写态的 `output_format`，
  `commit` 即发布点（B3-1a 已登记该发布归 exposure 波），语义同（提交序内一次写入、下游只读）。
- 门映射：上游 `channels==1 && UINT16` ⇔ 我方 `raw.is_some() && !raw.hdr`（`Mosaic::U16 ⇔
  !hdr`；`dt_image_is_raw` 的 RAW-only 与 `rawprepare_supported` 的 RAW|S_RAW 在可达集内门结果一致；
  sRAW 整图拒收是解码层既有行为（`pipe.rs:270-276`），非本批引入）。

### Q2 整幅统计投递：`IopModule` 可选钩子（选①，否决②③）

- 新钩子（默认空实现，既有模块零变化）：`fn prepare_full_stats(&self, data:
  &CommitData, input: &Plane<'_>, image: &ImageInfo, state: &PipeState) ->
  Result<(), PipeError>`（默认 `Ok(())`）。`Plane` 是 traits 自有借视图，L0 零新依赖。
- 调用点（管线侧，`stats()==WholeImage` 的节点）：整幅路在 miss 时 process 前调一次（`input`
  = `req.input` 的借视图，零取数）；流式路在 `plan` 后、件循环前调一次（全输入 extent 经
  `StreamInput` 取一次，多 WholeImage 节点共享该帧；取数失败吞掉→不置位→手动回落，与上游
  NULL 分支同构；取数前查 cancel）。`admit` 放行 `WholeImage`（删 `WholeImageStats` 变体并
  同步拒收测试），`Proxy` 维持拒绝（无消费者）。结果存提交数据的 `OnceLock`（`Send+Sync`；
  process 经 `get()` 读，未就绪 = 上游 histogram-NULL 分支 = 手动总量——逐位同构）。
- 否决②（管线直方图服务）：分桶语义（65536/u16/裁剪）是模块域知识，进管线则每类统计都要
  加管线面；①把上游 `_deflicker_prepare_histogram` 的模块归属原样保留。否决③（代理图）：
  非逐位。
- 范围/失效/线程：每 render 一次（提交数据每 render 重建，无跨 render 陈旧）；缓存命中跳
  过（键已含 input/事实/全节点参数，见 `cache.rs:151`）；钩子单线程先于一切 process，分块
  并行只读 `OnceLock::get`。钩子入口自门控（非 RAW/HDR 即 `Ok` 不置位）；空输入/`head_empty`
  跳过。语义 = **链输入整幅统计**（mipmap 源类）；节点输入统计未来另钩。代价：整幅路零新增；
  流式路多一次整幅取数（源无缓存 = 多一次全解码，实测登记；未来输入缓存可消，不在本批）。

### Q3 发布（中性名，注释写上游对应物）

- `PipeState.sensor_levels: Option<SensorLevels{black:u16,white:u16}>`（上游 `dsc.rawprepare`），
  `from_image`=None；rawprepare 的 `commit` 追加一行发布（已算出的两值；`!applies` 发布 0/0——该形下
  exposure 门恒关不可读；0/0 vs 上游恒发布计算值是安全偏离，未来第二读者须重估）。缺席（链无
  rawprepare）按 (0,0) 读 = 上游 dsc 零初值同构。
- `PipeState.linear_pass: LinearPass{valid:bool,offset,scale,compensation:f32}`（上游
  `piece->linear`，`pixelpipe_hb.h:74-80`），默认 `valid=false`（= `init_pipe`）；exposure
  的 `commit` 在手动模式发布（`offset/scale` 经 `_black_and_scale(总量)`，
  `compensation` 经补偿函数），去闪烁模式 `valid=false`。本波无读者。
- `processed_maximum[0..3] *= scale` 在 `process` 尾（`exposure.c:573-574`，lane3 不动）。

### Q4 按图默认值（经 B8-1 钩子，无新事实）

- `dt_is_scene_referred()` ⇔ 恒真（我方管线恒线性场景 referred，display 分支不可达，登记）。
- `dt_image_is_rawprepare_supported` ⇔ `image.raw.is_some()`；单色 ⇔
  `raw.monochrome||monochrome_bayer`；`multi_priority==0` 与 `dt_iop_is_first_instance`
  ⇔ 钩子 `first_instance`（两者分歧仅在多实例重排时，接受偏差登记见§7）。
- 发射格（f32 域）：`exposure=(单色?0.0f32:0.7f32)+baseline` 原序、`black=(单色?0.0:-0.000244140625f32)`
  （−2⁻¹²精确）；`compensate_exposure_bias=scene_raw&&first`、
  `compensate_hilite_pres=first`；`mode/percentile/target` 为常量走 commit 回落（MANUAL/50/−4，
  实现核对 DESC 默认与缺键回落同值），不发射。`enabled=false` 恒（上游 `imageop.c:404` 全模块默认
  关且 exposure 无覆盖，自动启用靠 C 阶段预设系）。单色臂生产恒死（`fill_facts` 三旗硬 false，
  公式保留；mono 旗标转写挂账§8）。

### Q5 对照架

- 新 `exposure` manifest（15 行，总行数 257→272；评审时 13/270，实现补了哨兵与常数两行，同机制）：`exposure.c` 取
  `44,49-53,62-75,101-111`（类型）/`346-385`（defaults）/`387-424`（histprep）/
  `426-475`（ev）/`479-518`（setup，跳过 477 的 GUI 前向声明）/`550-575`（process）/
  `578-638`（bias）/`651-683`（commit）/`685-701`（pipe）；`histogram.c` 取
  `30-50,54-70,74-160,164-199,204-305`（worker 类型/`_bin_raw`/RGB-Lab-LCh 他臂（switch 取址所需，
  不可达）/`_hist_worker/_histogram_max/dt_histogram_helper`）；`pixelpipe_hb.h:74-80`
  （linear 结构，shim 值嵌入先例同 wb_struct）、`pixelpipe.h:100-106,109-119`（直方图两结构）、
  `histogram.h:34-37`（ROI）、`image.h:137`（EXIF 哨兵）、`math.h:58`（sqrt2 常数）。
- 新桩：`dt_mipmap_buffer_t`（最小体）+`dt_mipmap_cache_get/release`（测试供 u16 缓冲的线程局域源）、
  `dt_is_scene_referred`/`dt_iop_is_first_instance`（线程局域 bool）、`dt_develop_t.iop`
  字段、`dt_image_t` 三浮点（bias/hilite/baseline）、piece `linear` 字段、
  `DT_MIPMAP_BLOCKING=3`；不可达 abort 桩：`dt_bauhaus_toggle_set_default`、
  `g_idle_add`、TU 内 `_show_computed`（gui_data 恒 NULL）。复用：`image_predicates.inc`
  谓词、`temperature_preview_pred.inc`（实现时 grep 确认存在）、`dt_alloc_aligned`、静默 `dt_print`。
### 评审意见 → 处置（`B82-design-review.log`：GO / 13 minor）

- M1 发布点行号 → 改引 `rawprepare.c:293-303`（Q1）。
- M2 sRAW 措辞 → 改述"可达集内门结果一致；整图拒收是解码层既有行为"（Q1）。
- M3 取数失败语义 → 选 (a) 吞掉→手动回落 + 取数前查 cancel（Q2，实现）。
- M4 变体去留 → 删 `WholeImageStats` + 同步拒收测试（Q2，实现）。
- M5 门控/空帧/head_empty → 钩子自门控 + 两跳过（Q2，实现）。
- M6 链输入限定 → 加"链输入整幅统计"限定句（Q2，代码文档同步）。
- M7 0/0 偏离 → 加安全偏离登记（Q3）。
- M8 浮点域 → f32 域 + 原序 + 字面量后缀（Q4，实现钉）。
- M9 锚点误引 → 改引 `imageop.c:404`；§8 前向引用改为§7（Q4）。
- M10 单色死臂 → 加死臂声明 + 挂账§8（Q4）。
- M11 回落核对 → 实现 checklist（Q4）。
- M12 桩 DESC → 实现时逐项核对，偏差记§7（Q6）。
- M13 复用确认 → 实现时 grep 确认 `temperature_preview_pred.inc`；`dt_mipmap_buffer_t` 明确为新桩（Q5）。
- 观察（`p_width/p_height` 系裁剪后）：记§7；Q1 无需 ROI 映射故无影响。

## 2 管线设施

- 钩子：`IopModule::prepare_full_stats(&self, data, input: &Plane, image, state)
  -> Result<(), PipeError>`（`iop-traits/src/module.rs`，默认 `Ok(())`；L0 零新依赖，
  中性名）。整幅路在 miss 时 `process` 前调一次（`render.rs`，借 `req.input` 零取数）；
  流式路在 `plan` 后、件循环前调一次（`stream.rs::prepare_stream_stats`，全输入 extent
  经 `StreamInput` 取一次、多节点共享；取数失败吞掉→不置位→手动回落，取数前查 cancel；
  空输入/`head_empty` 跳过）。`admit` 放行 `WholeImage`（删 `StreamRefusal::WholeImageStats`
  变体 + 同步拒收测试），`Proxy` 维持拒绝。结果封提交数据 `OnceLock`，分块并行只读 `get()`。
- 发布：`PipeState.sensor_levels: Option<SensorLevels{black,white:u16}>`（上游
  `dsc.rawprepare`，`from_image`=None；rawprepare 的 `commit` 追加一行发布已算出的两值，
  像素/默认/ROI 零动）+ `PipeState.linear_pass: LinearPass{valid,offset,scale,
  compensation}`（上游 `piece->linear`，默认 invalid；exposure 的 `commit` 在手动模式发布）。
  `processed_maximum[0..3] *= scale` 在 `process` 尾（lane3 不动；分块重置沿现有机制）。
- 测试：管线 4 新测（`WholeImage` 流式≈整幅逐位 + 每 render 各调一次 + 缓存命中跳过/新输入重算 +
  全幅取数拒绝回落存活；`Proxy` 仍拒）；`engine` 拒收透传测的假模块改 `Proxy` 声明（意图不变）。

## 3 对照架与探针

- 片段 15 行（`extract.sh exposure`，257→272，`--check` 全绿）：`exposure.c` 类型/默认/
  直方图准备/EV/setup/process/偏置/commit/pipe 九段 + `histogram.c`（worker 类型/`_bin_raw`/
  RGB-Lab-LCh 他臂/`_hist_worker/_histogram_max/dt_histogram_helper`）+ linear 结构 +
  直方图两结构 + ROI + EXIF 哨兵 + sqrt2 常数。`build.rs` 登记 TU + 15 引用。
- 桩：`dt_mipmap_cache_get/release`（线程局域测试缓冲）+ `dt_is_scene_referred`/
  `dt_iop_is_first_instance`（线程局域 bool）+ `dt_develop_t.iop` + `dt_image_t` 三浮点 +
  piece `linear`（`exposure_linear.inc` 值嵌入，wb_struct 先例）+ `DT_MIPMAP_BLOCKING=3`；
  不可达 abort 桩：`dt_bauhaus_toggle_set_default`、`g_idle_add`、TU 内 `_show_computed`、
  两他臂 worker 声明。复用：`image_predicates`、`temperature_preview_pred`、
  `dt_alloc_aligned`、静默 `dt_print`。入口存储一律栈上（并行测试无竞态；旧入口的
  `static` 在本批实测竞态，见§7 D8）。
- Rust 边界：`run_exposure`（输出平面 + `black/scale`/修正值/linear 记录/`processed_maximum`/
  65536 桶探针）+ `exposure_defaults`（七参数回读，百分位/目标以哨兵验"未触碰"）。
- 直方图公共件：`lightamer-raster/src/histogram.rs`（`histogram_raw` + `RawHistogram`；
  bins 装箱——256KB 栈数组在默认测试栈下溢出，见§7 D9；4 单测）。

## 4 门与数值（逐位表）

| 门 | 内容 | 结果 |
|---|---|---|
| 手动 8 工况 | exposure/black 网格（含 `black≥white` 两钳制臂）× 开关 4 组合 × bias 哨兵/±5 钳/hilite −1..4 钳/>0 门/baseline 非干扰 | 像素 + linear 记录 + pmax 逐位绿 |
| 手动栅格 | 非 RAW + 双开关开（补偿照算，钩子见 RGBA 即退） | 同上逐位绿 |
| 去闪烁合成 | 16×16 斜坡 + 0/65535/黑白边界值；百分位 0/50/100；EXIF 非零验补偿忽略 | 65536 桶逐桶 + 像素 + pmax 逐位绿，linear 双 invalid |
| 裁剪映射 | C 侧 20×12 非零裁剪盒 vs 我方 15×9 预裁剪平面 | 桶/像素/pmax 逐位绿 |
| 双关闭腿 | 非 RAW（flags 0）+ HDR（float 缓冲） | 手动回落逐位绿，无直方图，linear 双 invalid |
| DNG 整幅 | CC0 5G4A9394 全马赛克 | 桶逐桶 + 像素 + pmax 逐位绿 |
| 61MP ARW 整幅 | CC0 7RM5 全马赛克（61005568 采样） | 桶逐桶 + 像素 + pmax 逐位绿 |
| 默认值 4 一致面 | RAW 首实例/RAW 次实例（multi 1）/非 RAW/单色 | 四格逐位 + 哨兵未触碰 + 不启用 + 三键不发射 |
| 默认值 3 偏差面 | multi 重排两形 + display-referred | 双边各断言钉住（接受偏差） |
| 流式对整幅 | 真 exposure 经管线两入口（去闪烁 + 手动，各 4 带） | 逐位绿 |
| 模块单测 | 钳制分支/补偿钳制与哨兵/百分位选秩 | 3 绿 |
| 管线单测 | 见§2 | 4 绿 |
| raster 单测 | 计数/空/域外钳制/桶数 | 4 绿 |

## 5 计时探针（61MP，release；机器不安静 → `UNRELIABLE`）

- 环境：空闲 67%、swap 已用 5.99GB（>2GB）、1 分钟负载 2.05（>2）→ 不安静，
  读数标 `UNRELIABLE`，如实记录、不循环重跑。
- 手动：中位 42.5ms = 0.697ms/MP（三轮 42.5/47.9/25.8ms；逐点 10 线程）。
- 去闪烁：prep 中位 31.1ms = 0.510ms/MP（三轮 35.9/31.1/17.1ms；串行分桶）+
  process 中位 ~32ms，total 中位 63.8ms = 1.046ms/MP。
- 代价结论：流式开去闪烁时，整幅取数之外新增 prep ≈ 31ms（61MP、UNRELIABLE）；
  整幅路无新增取数（借视图）。

## 6 全套校验命令与结果

- `Scripts/machine-guard.sh` → GUARD PASS（多次：实现前 free 71%、构建前 73%、校验 74%/67%）。
- `cargo build --workspace --all-targets --locked` → 0 警告 0 错误（2m08s）。
- `Scripts/rust-test.sh` → fmt OK + clippy OK + **passed 1201**（基线 1180 + 21 新测：
  管线 4 / exposure 模块单测 3 / raster 4 / exposure_oracle 9 / exposure_stream 2，
  另改 1 engine 拒收测声明；0 失败；doctest 1 绿）。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` → 零警告（2m39s）；
  `cargo xtask layers` → 31 包 OK；`check-order-sync` → 97 模块 OK；
  `check-no-iop-names` → 4 根干净；`cargo deny check` → 四项 ok。
- 16 模块 `extract.sh <mod> --check`（15 旧 + exposure）→ 全 OK；
  `--pincheck` → `PINCHECK OK`。
- 七 `Scripts/rust-*-demo.sh` → 全 `ALL GREEN`。
- `develop_gate`（61MP release `--ignored`）→ **PASS**（44.41s；内存线内：空闲 67%
  ≥55%、swap 5.99GB <8.5GB）。
- 计时探针（61MP release `--ignored`）→ 见§5（UNRELIABLE）。

## 7 偏差（任务书预判 vs 实读源码）

- D0 `p_width/p_height` 系裁剪后：fill_facts 取裁剪后 active 宽高（`image.rs:114-117` +
  `pipe.rs:159-162`），非任务书所称"裁剪前全尺寸"。Q1 无需 ROI 映射故无影响；直方图以
  平面 `w×h` 为 `pixels`。
- D1 发布点行号：设计初引 `rawprepare.c:293-300`，实读发布行 302-303 → 改引 293-303。
- D2 sRAW 措辞：可达集内门结果一致；整图拒收是解码层既有行为，非本批引入。
- D3 manifest 13→15 行：编译漏符号补了哨兵与 sqrt2 两行，同机制；`histogram.c` 他臂为
  switch 取址所需（不可达 abort）。
- D4 total 键缺席：任务书未提；实现按 DESC 默认回落（MANUAL/50/−4），M11 核对通过。
- D5 桩 DESC 核对（M12）：flags 组 order RGB multi 五项全对 fixture，无偏差。
- D6 `DT_IMAGE_MONOCHROME` 位值：`image.h` 实读 32768（=1<<15），非 `1<<16` 误记；
  oracle 常量用真值（单色默认值门绿为证）。
- D7 `multi_priority==0` vs 链首：两处分歧（重排首 born/迟来者）各钉一测，见§4。
- D8 对照架旧入口 `static` 存竞态：并行测试下 `manual_raster` 曾抖动红；本批新入口一律
  栈上存储（8B–2KB 量级，无栈压）。旧入口不动（非本批面）。
- D9 `RawHistogram.bins` 装箱：256KB 值数组按值经 `Ok` 返回时在默认 2MB 测试栈上溢出
  （卡线 2–3MB）；改 `Box<[u32]>` 后默认栈全绿。产品面无栈数组。

## 8 挂账

- 引擎消费按图默认值（任务书§0 待用户裁决；`enabled` 三态、`first_instance` 引擎求值点届时定）。
- `WholeImageStats` 拒因已删；`Proxy` 腿随首个消费者落地时复用本钩子模式。
- 单色 CFA 旗标转写（`fill_facts` 三旗硬 false；单色默认值臂公式保留、生产恒死）。
- `sensor_levels` 第二读者出现时重估 `!applies` 0/0 安全偏离。
- `levels`/`rgbcurve` 复用 `histogram_raw`（公共件已就位）。
- `legacy_params` 归 B12（本批不做）。

## 9 风险

- 流式开去闪烁多一次整幅取数（源无缓存 = 多一次全解码；见§5 实测）；未来输入缓存可消。
- `OnceLock` 置位失败静默（`let _ =`）：单线程预处理期唯一写者，不可达；分块期只读。
- 对照架旧入口 `static` 竞态仍在（D8；非本批面，未修）。

## 10 自审处置

自审结论：`PASS / 0 error + 6 minor`（`B82-review.log`，复审日志原文不动）。6 条全处置（代码修 6）：

- M1 审计行号越界 → §31 `:578-642` 改 `:578-638`（GUI inverse 未转写）。
- M2 engine 注释过期 → `TestStats` 注释改 proxy statistics（声明改后同步）。
- M3 两路 state 新鲜度 → 选文档方案：hook 文档 + render 调用点注释写明"只读 commit-stable
  发布"纪律（clone 整态每节点不值，当前唯一读 sensor_levels commit-stable）。
- M4 去闪烁臂 linear 残留 → 改整记赋值（手动臂 `LinearPass{valid:true,…}` / 去闪烁臂
  `LinearPass::default()`），消多实例链泄漏（clippy 顺手把 `!=` 改 `==` 正形）。
- M5 RGBA+automatic 腿 → `deflicker_off` 测内加第三腿（RAW flags + 4ch float 缓冲 +
  automatic）：像素/pmax/linear-invalid/零直方图逐位绿。
- M6 (0,0) 腿 → 模块单测钉 `deflicker_correction(50,-4,hist,0,0) == -inf`（C 同机复算一致）。
- 处置后重跑：fmt OK + 全仓严格 clippy 零警告 + exposure_oracle 9 绿 + 模块单测 3 绿 +
  管线 149 绿 + raster 24/4 绿 + doc 五包零警告 + engine 拒收测绿 + names 门绿。

## 11 验收清单

- [x] 设计先行 + 独立评审 GO（13 minor 全处置，见 §1）
- [x] 管线设施：预处理钩子 + `admit` 放行 + 两处发布（§2）
- [x] 原始直方图公共件（逐桶对照，§3）
- [x] `exposure` 模块（替换桩，七字段 + commit + process + 钩子 + 默认值）
- [x] 对照架（15 行片段 + 桩 + `run_exposure` 边界，§3）
- [x] 门：手动/去闪烁/默认值/流式逐位（§4）
- [x] 61MP 计时探针（§5，UNRELIABLE 如实记）
- [x] 文档六处 + 许可审计 §31 + NOTICE（纯追加）
- [x] 全套校验（§6：build/套件/doc/layers/order/names/deny/oracle16+pin/七演示/develop_gate 全绿）
- [x] 自审 PASS + findings 清零（§10，6/6 已处置）
- [x] 双提交（`refs #32`，不 push）+ 临时产物清理
