# B9-3 原片默认态：引擎消费 image_defaults

> 状态：收口。基线 `103d2728`；`rust-test.sh` 基线 passed **1317** / failed **0** / ignored **29**。

## 0 结论头

空设置照片经引擎渲染出默认链：Q1 保 `bool`（三态无行为差）+ hook 加 `kind`；6 新钩（rawprepare/highlights/
demosaic/colorin/colorout/gamma）+ flip 条件化；引擎沿注册表链补默认实例（设置获胜、关态不复活），探测门加
`modules.is_some()` 分支，Export 恒重排。17 模块默认态全钉（RAW/栅格双列），小帧 7 组成测绿，
全套 **1345/0/32**（+28/+3），六演示零改全绿。设计三审收敛（NO-GO/19→NO-GO/5→GO/1）；61MP 三门因 swap 线未跑归塔台。

## 1 设计（先行，Q1–Q5）

实读：本仓 `iop-traits/{module.rs:24-34/124-146,image.rs:19-95/210-238/344-396,kind.rs:13-22}`、
`engine/render.rs:115-132/227-262/348-383/767-905/982-1150`、`engine/engine.rs:1039-1119`、
`registry/lib.rs:73-87`、`history/settings.rs:274-289/417-428`、`pipeline/{chain.rs:25-56,cache.rs:120-202,render.rs:467}`、
`cli/{develop_probe.rs:30-298,raw_input.rs:154-216}`、六模块 commit 回退（rawprepare `:146-268`、highlights `:242-340`、
demosaic `:247-425`、colorin `:319-503`、colorout `:506-543`、gamma 全文）、17 implemented 清单（build.rs `create` 探测）；
上游 @ `0217b5f1d5` 经 spike `refs/dt-master`：`pixelpipe_hb.c:530-573/595-700/847-941/982-1010/3689-3714`、
`imageop.c:245/1551-1582/4529-4545`、`image.c:178-272`、各模块 `reload_defaults`/`default_enabled`（见 Q3 表）。

### Q1 三态：保留 `bool`，不加类型

引擎对「无意见」（默认实现：空参数 + `false`）与「默认关」（override 报 `false`）行为完全一致：都不补节点。
无行为差就不加类型：`ImageDefaults.enabled` 保持 `bool`，文档改写为准——默认实现 = 无意见、永不进链；
报 `true` = 默认开、补启用实例。唯一签名改动：加 `kind: PipeKind`（traits 内类型，管线侧为重导出，单类型零转换；
commit 读 kind 已有先例——hotpixels `markfixed` 同款门）：gamma 的回答与管线种类有关（Q3），别家忽略该参数。
波及 7 定义（trait 默认 + 5 override + 1 traits 测试 fake）+ 18 调用（模块单测/oracle 测 + traits 单测 + 探针 1 处），11 文件，编译器兜底（m1）。

### Q2 引擎消费点

- `sort_chain_for` 加 `defaults: Option<(&ImageInfo, PipeKind)>`：预排传 `None`（无事实不补；结果只供取消路径的
  skipped）；探测后与取帧后传 `Some` 并**恒重排**（现 `if is_raw` 两处改无条件——栅格也要补）。单源（M9）：
  `Some` 时 `raw` 实参必须等于 `image.is_raw()`，实现内 `debug_assert!` 钉死；预排 `None` 沿用 `false`。
- 补链规则（通用代码，零模块名）：`present` = 设置实例 id 集（Full 下再 ∪ 显示辅助 id 集，M11；余种类辅助未并入不计）；
  沿 `raw`/`jpg` 链表依次问 `source.lookup(id)`——`None`（桩/未知）静默跳过，`Some(m)` 问
  `image_defaults(image, true, kind)`；`true` → `PipeNode { multi: 0, params: 默认 cells }`，`false` → 不加。
  默认关不记 skip（~90 行噪音非用户可动作）；默认开经 nodes → pipe trace → `RenderRecord` 可见（m5，与设置节点同）。
- 合并：设置节点与默认节点稳定排序——链内按表位交错（默认节点恒表内），表外（设置独有）缀后按 `(id, multi)`。
- 探测门：`kind.auto_streams() && !nodes.is_empty()` → `kind.auto_streams() && (!nodes.is_empty() || modules.is_some())`。
  注册表全实现源下有效链恒非空（恒开两件），空设置且无启用辅助时旧门假（M3：`None` 源仍可空，空链处理全保留）；
  `None` 时回落旧门精确成立（无件可问 = 预排即终排），消掉 M1 的纯浪费情形。代价（M1 重写）：生产源探测廉价
  （`RawFileSource` 只读元数据）；默认 probe 源（合成/测试源）在 Full/Export 付整帧 double-fetch（trait 默认即整帧取
  `:256-262`），属测试源可接受代价。Preview/Thumbnail 仍不探测，取帧后走同一补链点。连带（M2）：改 3 处行内注释
  （`:1005-1007`、`:1041-1042`、`:1118-1119`，去 empty 断言）+ `probe` 文档（`:234-252`）+
  `jobs_that_cannot_stream_never_probe`（零改，None 臂仍过，注释限定 None 源）+ 新测 `empty_chain_with_module_source_probes_on_streaming_kinds`（Some 源空链探测 1 次）+ 核 `empty_chain_out_of_budget`
  （预期仍过；Preview 免检）。问答次数（m4）：Full/Export 整帧 2（探测后 + 取帧后）、流式直接 1、Preview/Thumbnail 1；
  引擎测断每次 sort，cli 测断终链。假设（m6）：源须保证 probe/fetch 默认相关位一致（方向/raw/单色），`RawFileSource`
  同 meta 派生天然满足。
- 种类：Full/Preview/Thumbnail 默认链含 gamma，Export 不含（hook 内 kind 门，Q3）。缩略图/预览与整帧同 helper。
- 缓存：管线键已折 kind + input_id + process + 全节点 + 几何 + 图像事实（`chain_keys_with_image`，render 唯一调用）；
  默认是事实的纯函数，无键改动。`state_digest` 系 UI 态摘要非渲染键，不动。`KeptImages` 按辈分键，不动。
- 上游对位：补链 + 设置覆盖 ≡ `synch_all` 先重置后重放（`:847-941`）；`_synch` 纠偏（`:622-648`）不镜像——
  塔台令设置获胜（用户显式关的不复活），已登记偏离；`INT_MAX`/`module_filter_out` 无对应物（注记）。另登记（M8）：
  隐藏/条件模块的 commit 强制不镜像——gamma-export 窗（设置显式开在 Export 下我方渲染）、finalscale 管型门
  （设置显式关在 Export 下我方保持关）、overexposed 会话门（设置显式开在非 Full 下我方渲染）；三者经 UI 不可达
  （HIDDEN/assist），仅程序化/XMP 设置可触发。hotpixels/cacorrect 支持门我方 commit 已镜像为 `applies` 熄火
  （`hotpixels/mod.rs:176/401`、`cacorrect/mod.rs:384-398/581`），生产域同效（R2-m4：合成 S_RAW 非单色为已知分叉，归 m7 合成域）。

### Q3 先打印后钉（17 implemented 全表，RAW(Bayer)/栅格两列；证据链见 §2 表）

- rawprepare：`reload_defaults :920-944`，`:940` rawprep && !normalized → `{left:0,top:0}` + `raw && !normalized`。
  偏离：本管线马赛克预裁剪，故零裁剪（与探针 `rawprepare_params` 同值）；`is_normalized` 仅 HDR 半（既有 commit 语义）。
- temperature：既有（`matrix_supported` = RAW-ish && !MONOCHROME，`image.c:261-265`；现代流臂既有偏离不动）。
- highlights：`reload :1281-1341`，`:1295` rawprep && !monochrome → 空参数 + `raw && !mono && !mono_bayer`。
  mode/clip 缺席即落 OPPOSED/`min(1,limit)`，commit 对非 RAW/4Bayer 强制 CLIP（`:379-383`）——与 reload 同值。
- demosaic：`reload :1842-1873`，`:1860` raw || mono_sraw → 仅单色两臂显式（mono_sraw → MONO=7；其余单色 →
  PASSTHROUGH_MONO=3），余缺席（RCD）；`enabled = raw.is_some()`（本模型 presence ≡ RAW|S_RAW）。
  偏离：X-Trans/4Bayer 方法未转写，缺席 = 与显式空参同行为（X-Trans 走既有 PassMono + notice 回落）。
- colorin：`reload :2161-2412`，`:2163` TRUE → 仅两臂显式 type（栅格 → SRGB=1；4Bayer → LIN_REC2020=4），余缺席
  （ENHANCED → 内嵌矩阵，A7R5 落点）；恒开。栅格若缺席会落 LIN_REC709（commit 回退链），故必须显式。
- colorout：`init :1462-1468` TRUE（无 reload）→ 空参数 + 恒开（commit 缺席 = sRGB；导出 profile 覆盖无对应物）。
- flip：既有参数（NULL）+ **enabled 改条件**：`resolved != NONE`（`commit_params :411-424` 的 NONE-disable 折入
  hook——本 commit 不能改 enabled 位，故 hook 答 commit 后有效态；`:485` TRUE 为重置态）。无 tag(-1)→关。
- crop/exposure/lens：既有 `false` 不动（crop `:889-901` + C-0 不做；exposure/lens 全文无赋值 = `default_init :245` FALSE）。
- gamma（新）：`init :333-341` TRUE + 导出 `process_no_gamma`（`:3689-3714`，调用点 `imageio.c:1367/1394`；
  上游系 render 窗内临时关（`:3712` 重启用）、非默认关，我方以 kind 门等效）→ 空参数 + `enabled = kind != Export`。
- hotpixels/cacorrect/cacorrectrgb/dither：默认 hook（关）——上游各为 FALSE（`:464` 无赋值/`:1724-1732`/
  `:889` 无赋值/无 reload 无赋值）。dither 的导出位深 commit 门为缺口（注记）。
- finalscale：默认 hook（关）——偏离：上游 init TRUE（`:260`）+ commit 门（`:231-239`，门 `:236-238`
  导出/终图/GUI 全管），但本管线以 `final_out` 原生定尺寸；未缩放渲染下恒等（develop_gate 22MP 全尺寸五变体为证），
  缩放导出/缩略图导出等价性挂账（待缩放门，M10）。
- overexposed：默认 hook（关）——上游 init TRUE（`:433`）+ commit 门（`:413-417`，赋值 `:416`
  会话开关 && Full && GUI）；我方会话面 = display_aux，设置/辅助显式开仍走老路。
- 默认链（M12，按 kind 分写全序；键值见各 DESC）：Export RAW EXIF-1 = 六件
  rawprepare(1.0) → temperature(3.0) → highlights(4.0) → demosaic(8.0) → colorin(28/33) → colorout(70/89)
  （塔台锚点 ✓）；Full 加 gamma(78/96) 七件；EXIF-8 在 demosaic 后插 flip(16/18)；栅格 =
  colorin → flip? → colorout → gamma?（flip jpg 28.0/19 在 colorin 28.0/10 **后**——M12 称 flip 在前有误，见 §2）。

### Q4 历史交互（history 零改动）

删实例 → 下次渲染补回默认（默认是每渲染现算，不入库）；`enabled=false` 记 SKIP_DISABLED、不复活；
任一 multi 的实例即压住该 id 默认（默认恒 multi=0、`first_instance=true`，依据 `imageop.c:4529-4545`
同 op 首模块即首实例，m2）；显示辅助 id 计入 present 仅 Full（M11）；`develop.reset` = 空设置 = 全默认
（无代码，语义即得）。注记：exposure 首实例臂（0.7EV 等）只改 params 而 exposure 恒关 → 默认路 dead（m2，无害，勿优化）。

### Q5 验收

- 引擎 crate（假模块，id 取自注册表派生零字面量——`assist_id()` 体例，链内交错可测）：补开/跳关/跳无意见；
  关态不复活；RAW/栅格各问一次；multi 压住；辅助压住（present 集单测）；kind 透传（假模块按 kind 变答案，
  通用地证 gamma 接线）；合并序；每次 sort 问答次数（m4）。单轮全表问答开销实测进报告（m3，预期 µs–ms）。
- cli tests（真名）：合成小 RAW 经引擎渲染断 Export 链恰六件且序对 + Full 七件；合成栅格链按表不同；
  竖拍小样出图宽高互换；各 hook 输出经引擎（cells 直入 PipeNode，无 SettingValue 中转，无精度中转风险）。
- 61MP `#[ignore]` ×2 + 几何 `#[ignore]`（内存线，跑不了归塔台）：见任务书 Q5（量化复用探针 `quantize`/`write_rgb16_png`）。
- 既有演示：模块源无注册表真件时补链 no-op（lookup 全 None）——六演示预期多半不动，动则举证后更新。
- 生产覆盖注记（m7）：B9-3 生产输入 = Bayer/4Bayer RAW + 栅格（`fill_facts` 仅单色三位恒 false，4Bayer 已贯通）；
  单色/S_RAW 臂由合成事实单测钉语义，fill 贯通挂后波。

## 2 评审意见 → 处置

一审 `waves/B93-design-review.log` 首行：`NO-GO / 19 issue`（M1–M12 + m1–m7；另附已核对无误清单，
覆盖 Q1/Q4/Q5/缓存/合并序/红线 6/17 清单/常量——免再审）。逐条实读核对后处置如下，设计节已按处置改完。

| # | 评审意见 | 核对与处置 |
|---|---|---|
| M1 | 代价论证错：默认 probe 系整帧取非小帧；`None` 空链探测纯浪费 | 收：代价段重写（默认源付整帧 double-fetch，测试源可接受）；门加 `modules.is_some()` 分支——`None` 回落旧门精确成立，浪费情形消除 |
| M2 | 探测门连带漏 3 注释 + probe 文档行号 + 1 测试核查 | 收：连带清单补齐（`:1005-1007`/`:1041-1042`/`:1118-1119` + `:234-252` + `empty_chain` 核查 + Preview 免检） |
| M3 | “有效链恒非空”不成立（`None`/部分源可空） | 收：限定“注册表全实现源下”；空链处理保留声明入设计 |
| M4 | colorin reload 范围错（应 `:2161-2412`） | 收：`git show` 实证 2161/2412，设计改 |
| M5 | overexposed commit 门错（应 `:413-417`/赋值 `:416`） | 收：实证同左，设计改 |
| M6 | finalscale commit 门截掉 GUI 臂（应 `:231-239`/门 `:236-238`） | 收：实证同左，设计改 |
| M7 | no_gamma 漏重启用行（应 `:3689-3714`） | 收：实证 `:3712` 重启用，设计改 + 补“窗内临时关”一句 |
| M8 | commit 强制与设置获胜冲突未登记 | 收：gamma/finalscale/overexposed 三门登记偏离（UI 不可达）；hotpixels/cacorrect 按评审第二选项举证已镜像（`applies` 熄火本仓行号），无偏离 |
| M9 | raw 与 defaults 双源无一致性约束 | 收：`Some` 时 `debug_assert!(raw == image.is_raw())`，预排 `None` 沿用 false |
| M10 | finalscale-off 只证全尺寸，缩放路未析 | 收：偏离收窄为未缩放恒等 + 缩放等价性进 §9 挂账 |
| M11 | present ∪ 辅助缺 kind 限定 | 收：仅 Full 并辅助 id；余种类纯设置 id |
| M12 | 默认链缺 kind 限定 + 栅格 flip 位序 | 半收：kind 分写收（Export 六/Full 七全序）；flip 在 colorin 前**驳回**——夹具 flip jpg 28.0/19 在 colorin 28.0/10 后（`check-order-sync` 与上游对齐），栅格序 = colorin → flip? → colorout → gamma? |
| m1 | 签名波及未列 | 收（计数订正二轮修正：7 定义 + 18 调用 / 11 文件——一审“5+2+1”漏调用点，二轮 R2-M1 指 fake 系定义非调用；`grep` 实数），+ 单类型句 |
| m2 | first_instance 依据 + exposure 死臂 | 收：引 `imageop.c:4529-4545`（实证同 op 首模块）+ 死臂注记 |
| m3 | 全表问答开销未析（lens 查库） | 收：预期 µs–ms + 实现实测进报告 |
| m4 | 问答次数歧义（整帧 2 遍） | 收：按种类枚举（整帧 2/直流 1/预缩 1），测法分层 |
| m5 | 默认开可观测位 | 收：nodes → trace → record 一句 |
| m6 | 流式默认基于 probe 事实 | 收：probe/fetch 默认位一致假设 + RawFileSource 同源句 |
| m7 | 单色臂生产不可达 | 收：生产覆盖注记 + fill 贯通挂后波 |

二审 `waves/B93-design-review.log`（`--- second round ---`）：`NO-GO / 5 issue`（R2-M1 + R2-m1–m4；
一审 19 条处置真实性全过，M12 驳回独立实证通过）。逐条实读核对后处置如下，设计节已按处置改完（二审修订版）。

| # | 评审意见 | 核对与处置 |
|---|---|---|
| R2-M1 | m1 计数订正错：7 定义非 6（漏 traits 测试 fake 本体系定义） | 收：`module.rs:524` fake 系 `impl IopModule` 定义无疑（实读签名同形）；设计与 §2 m1 行同改“7 定义 + 18 调用 / 11 文件” |
| R2-m1 | 三处交叉引用大小写错（M5/M4/M6 实指 m5/m4/m6） | 收：三处笔误同改（三审 R3-m1 补遗第四处 `:98` Q5 同标签，一并改小写） |
| R2-m2 | “旧门对空设置永假”过断（Full + 启用辅助时旧门真） | 收：限定“空设置且无启用辅助时旧门假”（`render.rs:857-878` + `assist_id` 测为证） |
| R2-m3 | m7 把 4Bayer 并入挂账错（4Bayer 已贯通） | 收：`pipe.rs:166 four_bayer: is_four_bayer(...)` 实证；注记与 §9 同收窄为单色/S_RAW |
| R2-m4 | M8“同效无偏离”缺生产域限定（合成 S_RAW 非单色分叉） | 收：补生产域限定句，分叉归 m7 合成域 |

三审 `waves/B93-design-review.log`（`--- third round ---`）：`GO / 1 issue`（R3-m1 minor 笔误，不挡 GO；
二审 5 条处置真实性 5/5 全过）。处置：R3-m1 收——`:98`（M4）→（m4），§2 R2-m1 行注记补遗。

## 3 默认态表（RAW / 栅格两列）

17 implemented 全钉（模块名单独测 + `default_chain.rs` 组成测 + `full_registry_ask_all_counts_answers` 计数测）。
上游 @ `0217b5f1d5`。

| 模块 | 上游 reload / init | 上游 `default_enabled` | 我方钩子 | RAW(Bayer) | 栅格 |
|---|---|---|---|---|---|
| rawprepare | `rawprepare.c:920-944` | `:940` rawprep && !normalized | `{left:0,top:0}` + `raw && !normalized` | + | − |
| temperature | `temperature.c:1615-1790` | `:1721` is_color_raw（先 `:1649` FALSE） | 既有：as-shot 归一 + `matrix_supported` | + | − |
| highlights | `highlights.c:1281-1341` | `:1295` rawprep && !mono | 空参 + `raw && !mono && !mono_bayer` | + | − |
| demosaic | `demosaic.c:1842-1873` | `:1860` raw \|\| mono_sraw | 仅单色臂显式（7/3），余缺席；`enabled = is_raw()` | + | − |
| colorin | `colorin.c:2161-2412` | `:2163` TRUE | 栅格显式 1、4Bayer 显式 4，余缺席；恒开 | + | + |
| colorout | `init :1462-1468`（无 reload） | TRUE | 空参；恒开 | + | + |
| flip | `flip.c:479-486` | `:485` TRUE（重置态） | 参数 NULL；`enabled = resolved != NONE`（`:411-424` 折入） | 视 EXIF | 视 EXIF |
| crop | `crop.c:889-901` | `:901` FALSE（`:960` 机内画幅 C-0 不做） | 既有全幅盒；关 | − | − |
| exposure | `exposure.c:346-384` | 无赋值 = FALSE（`imageop.c:245`） | 既有；关 | − | − |
| lens | 无 reload | 无赋值 = FALSE | 既有十字段；关 | − | − |
| gamma | `init :333-341` | TRUE | 空参；`enabled = kind != Export`（`process_no_gamma :3689-3714`） | Full 系 + / Export − | 同左 |
| hotpixels | `:464` | 无赋值 = FALSE | 默认 hook；关 | − | − |
| cacorrect | `:1724-1732` | FALSE | 默认 hook；关 | − | − |
| cacorrectrgb | `:889` | 无赋值 = FALSE | 默认 hook；关 | − | − |
| dither | 无 | 无赋值 = FALSE | 默认 hook；关（导出位深门缺口注记） | − | − |
| finalscale | `init :260` | TRUE + commit 门 `:236-238` | 默认 hook；关（偏离：管线原生定尺寸，未缩放恒等有据，缩放挂账） | − | − |
| overexposed | `init :433` | TRUE + commit 门 `:416` | 默认 hook；关（会话面 = display_aux） | − | − |

默认链全序（键值见各 DESC）：Export RAW EXIF-1 = rawprepare(1.0) → temperature(3.0) → highlights(4.0) →
demosaic(8.0) → colorin(28/33) → colorout(70/89)；Full 加 gamma(78/96)；EXIF-8 在 demosaic 后插 flip(16/18)；
栅格 = colorin(28/10) → flip?(28/19) → colorout → gamma?（非导出）。

## 4 引擎改动

| 文件 | 改动 |
|---|---|
| `engine/render.rs` | `sort_chain_for` 加 `defaults: Option<(&ImageInfo, PipeKind)>` + 补链（present 集 + 沿链问钩 + 稳定合并）+ `debug_assert` 单源；探测门加 `modules.is_some()` 分支；探测后/取帧后恒重排；4 文档位更新；`TestDefault` 假 + 9 新测 + 1 门测 |
| `iop-traits/module.rs` | hook 签名加 `kind` + 债注记定稿（bool 保留）+ fake/单测跟进 |
| 5 旧钩 | 加参（temperature/exposure/lens/crop 忽略；flip 条件化 `resolved != NONE`） |
| 6 新钩 | rawprepare/highlights/demosaic/colorin/colorout/gamma（见 §3）+ 各 2–3 单测 |
| 调用点 | 18 处加 kind 实参（模块单测/oracle 测 + 探针 `Export`）+ flip oracle 改条件断言 |
| `cli/tests/default_chain.rs`（新） | 7 常跑组成测（含 m3 问答计数） |
| `cli/tests/default_gate.rs`（新） | 3 `#[ignore]` 门（61MP ×2 + 几何） |
| 文档 | traits README + cli README 各一节（纯追加） |

## 5 历史交互

history 零改动。删实例 → 下次渲染补回默认（每渲染现算，不入库；`disabled_settings_stay_off_with_real_modules`
反向钉关态不复活）；任一 multi 压住（引擎 `settings_instances_suppress_their_default` 钉 multi-1）；
辅助 id 计入 present 仅 Full（`merged_assists_suppress_their_default_on_full_only` 双臂）；
`develop.reset` 提空设置即全默认（`develop.rs:522-548`，无代码即得，组成测空设置即 reset 态）。

## 6 门用例表

小帧常跑（`default_chain.rs`，7/7 绿，debug 0.07s）：

| 用例 | 样张/设置 | 断言 |
|---|---|---|
| Export 六件链 | 合成 Bayer RAW 64×48 + 空设置 | 链恰 `rawprepare → temperature → highlights → demosaic → colorin → colorout`，出图 64×48 |
| Full 七件链 | 同上 + Full | 六件 + `gamma` 收尾 |
| 栅格链 | 合成 RGB 64×48（无方向）+ 空设置 | Export `[colorin, colorout]`；Full 加 `gamma` |
| 竖拍转置 | 合成 RGB 64×48 方向 6 + 空设置 | 链 `[colorin, flip, colorout]`，出图 48×64 |
| 设置覆盖 | 小 RAW + `exposure` 实例 | `exposure` 入链（demosaic 后），余六默认 |
| 关态不复活 | 小 RAW + `temperature` 关实例 | 链缺 temperature，余五默认 |
| 全表问答计数（m3） | 合成事实 × Full/Export | 68 问（17 件 ×4），raw Full 7 / Export 6，栅格 Full 3 / Export 2；debug 计时 4.38ms（单渲染约 1.1ms，可忽略） |

61MP `#[ignore]`（`default_gate.rs`，3 门已写，未跑——内存线，归塔台）：

| 用例 | 样张/设置 | 出图 | 比对 |
|---|---|---|---|
| 默认导出对基线 | 7RM5（EXIF 1 前提）+ 空设置，Export | 9568×6376 | 基线无 sidecar 默认出图，`develop_gate` 四门容差 |
| EXIF-8 转置对基线 | ColorChecker（EXIF 8 前提）+ 空设置，Export | 6376×9568（宽高互换先断言） | 同上 |
| 引擎几何对探针 | 7RM5 + `flip`(5) + `crop`(0.25,0.25,0.75,0.75) 设置实例，Export | 3188×4784（§8 D1：任务书 3168×4752 系误算） | `develop-probe --flip 5 --crop` 同参出图逐字节等 |

内存线读数（两次）：套件运行时 free 62% / swap 9.73GB；静置后 free 63% / swap 9.65GB——swap 均 ≥ 8.5GB，
判停未跑，不循环重试。

## 7 全套校验命令与结果

| 命令 | 结果 |
|---|---|
| `Scripts/machine-guard.sh` | GUARD PASS（开工时 heavy=0 free=48%；门前复核见 §6） |
| `cargo build --workspace --all-targets --locked` | 0 警告 0 错误（4m14s）；`Cargo.lock` 零 diff |
| `Scripts/rust-test.sh` | fmt OK + clippy-clean + **1345/0/32**（基线 1317/0/29；+28 = 模块 12 + 引擎 9 + 组成 7，+3 ignored = 门；15m51s；首轮被本批 `Duration::from_secs(1800)` clippy 拦下，改 `from_mins(30)` 后重跑绿） |
| 自审补测后复验 | fmt clean；engine lib 107 / raw lib 43 / color lib 63 全绿；clippy 三 crate clean（+3 法皆加法，合 1348/0/32，未重跑全套） |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` | 零警告 |
| `cargo xtask layers` | 31 crates OK |
| `cargo xtask check-order-sync --upstream …/refs/dt-master` | 97 modules OK |
| `cargo xtask check-no-iop-names` | 4 roots clean（97 names） |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| 对照架 | 零触碰（无 extract.sh 事项） |
| 新增/改动二进制各三遍 | default_chain 7/7 ×3；engine lib 106 ×3；traits 49 / raw 42 / color 62 / geom 2 / display 59 lib ×3；flip 7 / crop 7 / lens 22 / exposure 9 oracle ×3；default_gate 3 ignored 确认 |
| 六轻演示 | b6-display / render / session / history / stream / decode 全 ALL GREEN（补链 no-op，期望零改） |
| 61MP | 未跑（§6 内存线读数），实现就位归塔台 |
## 8 偏差（塔台读数 vs 实读源码）

| # | 塔台读数 | 实读/实测 | 影响 |
|---|---|---|---|
| D1 | Q5 几何门出图 3168×4752（“9504×6336 转置后取四分之一盒”） | `decode --dump` 7RM5：meta 9568×6376（有效帧），margins 在右/下（right=160/bottom=280）；零裁剪默认（本批 + 探针同值）保持 9568×6376 → flip5 → 6376×9568 → 四分之一盒 = **3188×4784**；与 `flip_crop_gate` 未验期望一致 | 门按 3188×4784 写；塔台数值为误算（无 9504×6336 帧存在） |
| D2 | §1.3 `run_render_job`（`:995` 起） | `fn` 行在 `:982`（体 `:994` 起）；`:997` 预排/`:1008` 探测门/`:1030`/`:1122` 重排/`:1064`/`:1139` 终帧调用点逐条对上 | 仅起始行计数口径差，无实质 |
| D3 | §1.2 五旧钩 `enabled` 现值 | temperature(`matrix_supported`)/exposure false/lens false/flip true/crop false 逐个对上 | 无 |
| D4 | §1.10 默认启用位 11 行 | flip `:485`/temperature `:1351/:1649/:1721`/rawprepare `:940`/highlights `:1273/:1295`/demosaic `:1860`/colorin `:2163`/colorout `:1467`/gamma `:340`/crop `:901/:960`/exposure·lens 无赋值，逐行对上 | 无 |
| D5 | §1.11 经验锚点六模块链 | 机制落实：`synch_all` 先重置（`:847-941`）+ 空历史零重放；flip 重置开但 commit `:423-424` 对 NONE 即关（故有效链六件）；导出无 gamma 系 `process_no_gamma`（`imageio.c:1367/1394` 调用） | 印证设计（flip 条件化 + gamma kind 门） |

## 9 挂账

1. **缩放导出/缩略图导出与 finalscale 重采样的等价性**（M10）：finalscale-off 偏离只在未缩放渲染下有据（develop_gate 全尺寸）；缩放尺寸下“`final_out` 原生定尺寸 ≡ finalscale 重采样”无证据，待缩放门。
2. **单色/S_RAW 事实贯通**（m7/R2-m3/M4）：`fill_facts` 单色三位恒 false，单色臂生产不可达；语义已由合成事实单测钉，fill 贯通挂后波。（4Bayer 已贯通，不在挂账内。合成域已知分叉两则：demosaic S_RAW 非单色我方开/上游关；colorin 单色带矩阵我方走内嵌矩阵/上游强制 Rec709——各由负测钉死我方语义。）

## 10 风险

- 61MP 三门零实测：小帧组成 + 22MP 级以下证据不能证明 61MP 像素门过；几何门尺寸断言（3188×4784）若实跑分叉，
  按 §8 D1 的推导链复核（有效帧 → 转置 → 四分之一盒），探针侧同盒同参是第二证人。
- 默认 probe 源 double-fetch： Full/Export 空设置在默认 probe 源下恒两次取帧（设计已论证为测试源可接受；
  生产 `RawFileSource` 快路无此 cost）。
- 每渲染问全表：17 件 ×2（整帧路）≈ 2ms（debug 实测），release 更低；若未来钩子变贵（如在线查库），补缓存。
- 上游 `synch` 纠偏与 commit 强制不镜像（§2 M8 登记）：程序化/XMP 设置可造出上游不会渲染的链（如 Export 显式 gamma）；
  经 UI 不可达，属已知偏离。

## 11 自审处置

`B93-review.log` 首行：`FAIL / 1 error + 4 minor`（静态审查，未跑测试；日志原文不改——注：文件含 omp 输出编码
损伤字节（`file` 报 NEL 行终止 + 非 UTF-8 段），E1 节头半损但结论与改法齐全，处置按可读段落执行）。

| # | 自审意见 | 核对与处置 |
|---|---|---|
| E1 | 合并 `sort_by` 不稳定，同 id 多实例可被重排；改 `sort_stable_by` + 补保序测 | **驳回（核心前提错）**：`slice::sort_by` 文档稳定（"does not reorder equal elements"），且 `sort_stable_by` 在 std 中不存在（E0599 实证，编译器唯一近似是 `sort_unstable_by`）——所建议的"修复"编译不过。实现零改；采纳后半句，加 `same_module_multi_instances_keep_their_order_around_defaults` 保序回归测防未来误"优化" |
| M1 | 报告上游行号端点多处不准 | 收 6/驳 1：temperature `1615-1790`、synch_all `847-941`、reload_defaults `1551-1582`、rawprepare `920-944`、gamma init `333-341`、colorout `1462-1468`、cacorrect `1724-1732`——`git show` 逐个实证后改报告（§1 实读/Q2 对位句/Q3/§3/§8 D5）+ 本批三处新注释 + 两处既有注释（temperature `:904`、traits `:53/:127`，同文件顺手）；matrix 谓词 `261-265`**驳回**——`grep` 实证定义正在 261 行，自审误读 |
| M2 | jobs 测注释过时 + 报告误记 Some 臂位置 | 收：注释限定"无源空链"；报告连带句改记新测名（`empty_chain_with_module_source_probes…`，原句称改 jobs 测不实） |
| M3 | `check-no-iop-names` 只扫引号字面量 | 收（无动作）：预存工具缺口；本批引擎裸词 grep 零命中（自审已反向实证），门过得诚实 |
| M4 | 合成域两分叉未钉 | 收：加两负测钉死我方语义（demosaic S_RAW 非单色开 + 空参；colorin 单色带矩阵缺席）+ §9 注记补例外句 |

复验：`cargo fmt --check` 绿；`cargo test -p lightamer-engine --lib`（107 法）+ `-p lightamer-iop-raw --lib` +
`-p lightamer-iop-color --lib` 绿；`cargo clippy --locked -p lightamer-engine -p lightamer-iop-raw -p lightamer-iop-color --all-targets -- -D warnings` 绿。

## 12 验收清单

- [x] Q1 裁定 + 6 新钩 + flip 条件化 + 引擎消费（Q2）+ 表与钉表测试（Q3）+ 小帧常跑测试 + 设计评审 GO
- [x] A7R5 两个 `#[ignore]` 门已写出（未跑，归塔台）+ 引擎路几何门已写出（未跑，归塔台）
- [x] 历史交互测试（Q4，引擎假 + 真模块各一）+ 栅格列表 + 既有演示期望（零改，全绿）
- [x] 全套校验逐项有真实命令与结果（§7；61MP 按内存线如实记未跑）
- [x] 自审结论与处置闭环（§11）
- [x] 临时清理 + 提交（`refs #32`，不 push）
