# crates/ — Rust 工作区 crate 地图（A3R 已重排成分层布局）

> 规格正本：`.work/gsd/phases/rust-core/PLAN.md`（§2 架构基线、§3 逐波计划）
> 与 `PLAN-TABLES.md` T2（布局与预算）；分层正本：`FRAMEWORK.md` §1 与
> `FRAMEWORK-TABLES.md` T-F9。本文件只是一张索引，不复述规格。
> 依赖方向由 `cargo xtask layers` 强制（`xtask/src/layers.rs`）：
> 严格向下，同层只许走登记的链（L0 `[lightamer-geom, lightamer-color-math, lightamer-raster]`、
> L1 `[lightamer-meta, lightamer-decode]`、`[lightamer-color, lightamer-iop-color]`、L2 `[lightamer-registry, lightamer-history, lightamer-pipeline]`），
> 界面 crate 只许在 L5，`lightamer-testkit` 只许作开发依赖。

31 个包（`apps/lightamer-cli` 另计在 `apps/`；`lightamer-gpui` A7b 已建）：

| 层 | crate | 用途（一行） | 首填波次 |
|---|---|---|---|
| L0 | `lightamer-geom` | 区域：`Roi`（x/y/w/h/scale，dt 取整移植）+ 相交/合并/平移/换缩放/包含/子区域，checked 整数 | B1-a 已填 |
| L0 | `lightamer-raster` | 画面：`Frame`（缓冲+区域+格式，工作格式 float32 RGBA 预乘）+ 行区间/子视图/整体拷贝，u64 尺寸核算 | B1-a 已填 |
| L0 | `lightamer-color-math` | 颜色矩阵数学与曲线 helper，无 profile 状态 | B3 |
| L0 | `lightamer-iop-traits` | ModuleDesc/OrderKeys/ModuleGroup/ParamsDesc（自有设置模型）/ModuleFlags/ColorSpace/Control/HistoryKeys（A3）+ 对象安全 `IopModule`（commit/roi 对/tiling/process，JSON 参数 + 不透明提交）+ `PipeError` + 参数取值五 helper + `TilingReq`/`ImageInfo`/像素视图（含整片访问器）+ 按行并行 `par_map_rows`（rayon，与串行逐位相同）+ B1d-a 流式声明（`stats` 默认 `Local` + `check_overlap_covers`）+ B8-1 按图默认值钩子（`image_defaults`，默认空表 + 不启用）与常在 `ExifFacts` | A3 已填 / B1-a 接口已填 / B1-b 并行工具 / B1d-a 流式声明 / B8-1 钩子与事实已填 |
| L0 | `lightamer-sysmem` | 硬上限字节预算：`Budget`（超限是错）+ RAII `Grant`（drop 归还）+ 共享 `SharedGrant`（`Arc` 授权，随画面走）+ 余量可问，线程共享 | B1-a 已填 / B1-b 共享授权 |
| L1 | `lightamer-iop-raw` | raw 段模块桩 8 个（rawprepare/demosaic/…；`build.rs` 扫 `src/modules/*/mod.rs` 自动发现） | A3 桩 / B3 起填像素 |
| L1 | `lightamer-iop-geom` | 几何模块 21 个（lens/crop/…；`lens`/`cacorrect`/`cacorrectrgb`/`flip`/`crop`/`ashift` 已填像素，其余桩） | A3 桩 / B7 起填像素（B7-2 首填 `cacorrect`，B7-3 填 `cacorrectrgb`，B8-4 填 `lens`，B9-1 填 `flip`/`crop`，B10-1 填 `ashift` 手动路径，B10-3 出 24 MP 透视演示与重门） |
| L1 | `lightamer-iop-color` | 颜色模块桩 22 个（temperature/colorin/colorout/…；temperature 与 colorin 已填像素，其余桩） | A3 桩 / B3-2a 起填像素 |
| L1 | `lightamer-iop-display` | 显示段模块桩 46 个（exposure/曲线/finalscale/gamma/…） | A3 桩 / B3 起填像素（highlights 首用） |
| L1 | `lightamer-meta` | 内嵌元数据解码与 sidecar helper | B2 |
| L1 | `lightamer-color` | 色彩管理：lcms2 薄封装（`white_point_from_temp`）+ `matrix`/`lab`/`profile`（填充 3×3、Lab/XYZ/ProPhoto/HSV、ICC 档案机器；UP1-colorin 首填） | B3-2a 首填 / UP1-colorin |
| L1 | `lightamer-lensfun` | lensfun 0.3.4 库座位：子模块钉 `101c745e` 的静态库构建 + C API 安全封装（`LensfunDb` 装载/查找 + `Modifier` 三校正；FFI `unsafe` 限本 crate 内） | B8-0 已填 |
| L1 | `lightamer-blend` | 均匀不透明度混合（B14-0）：`BlendSettings`（0–100）+ 显示 RGB / Lab 两条 normal 原位混合（上游 `_blend_normal_unbounded` 双文件逐字转写，对照架 `blend` 3 段）；栅格化与成形蒙版归 B14-1 | B14-0 已填 |
| L1 | `lightamer-decode` | rawspeed C ABI shim + 安全包装（B2-a 已填：子模块钉 `b94b92bf6`、薄 C 接口、单例相机库、9 码错误表；B2-b 已填：纯 Rust 栅格解码 JPEG/PNG/TIFF + EXIF 光学参数 + 内嵌缩略图，10 码错误表，`rs_thumb` 占位移除；B8-1 已填：`exif.cc` 判定树纯函数 `facts` + 扩展 `read_exif` + `pipe_image`/`pipe_image_for_raster` 事实装配） | B2-a 已填 / B2-b 已填 / B8-1 事实已填 |
| L1 | `lightamer-scenes` | 成像测试共用的确定性测试场景 | A5 |
| L2 | `lightamer-registry` | 描述聚合 + 按标识查找 + raw/jpg 默认顺序链（`(prio,tie)` 排序）；夹具 `lightamer-registry/fixtures/dt-order-*.json` | A3 已填 |
| L2 | `lightamer-history` | 照片设置（宽容 serde + 规范 JSON + FNV 缓存键）+ 快照历史栈 + 处理版本号（`HISTORY_LIMIT` 200）+ B13′-b1 栈重建（`from_steps`）/ 调整合并（`merge_adjustments`，模块/参数两档）/ `INITIAL_LABEL` 公开 | A4b 已填 / B13′-b1 落库接口 |
| L2 | `lightamer-pipeline` | 管线内核（A3R 由 `dt-core` 改名）：有序链提交 + 前推/反推几何 + 格式协商（只出计划）+ ptp 分块决策（含单块下限）+ 四实例配额（物理内存公式，B1-b2 删单块上限）+ 预算配对画面 + B1-b 执行（`Pipe` 渲染入口 + 链式缓存键/LRU + 分块执行 + 取消 + 分类型错误）+ B1-b2 修正（即时写缓存 + 分配前淘汰让路 + 上限公式与前置拒绝）+ B1-c 渲染记录只读面（`NodeReport` + `Pipe::last_trace`，命中/调用数/毫秒）+ B1d-a 行带流式（`render_stream` + 双模式规划器 + 输出落盘）+ B1d-c 区域来源入口（`StreamInput` + `StreamRequest` + `render_stream_from`） | B1-a 已填 / B1-b 执行已填 / B1-b2 修正已填 / B1-c 记录面 / B1d-a 流式已填 / B1d-c 直流 |
| L3 | `lightamer-catalog` | 会话包：四目录布局 + SQLite schema v1（T-B1）+ 只追加迁移架 + 在线备份 + 单写者锁（LightCraft lock.rs 改造）+ 路径换算 + `_meta`（含 display_aux 槽位）+ B12′-b 整包备份/恢复（在线备份 + 文件拷 + 进度/取消）+ 只读校验 + 失联扫描 + 模板 + 主机名 + B13′-a 照片最小登记（照片行/默认快照/第 0 步单事务）+ 历史写路径（快照去重写 + 游标移动 + 读回 + 孤儿回收，`HistoryWriter` 单事务多推）+ B13′-b1 第 0 步标签对齐 `INITIAL_LABEL` / `HistoryWriter::move_cursor` | B12′ 已填 / B13′-a 历史落库 / B13′-b1 对齐 |
| L3 | `lightamer-preview` | 预览缓存：内存 LRU + 磁盘缩略图 + 预取 | B15 |
| L3 | `lightamer-apple` | Apple 边界：macOS 探针/空后端双实现 + 能力表（A6 已填；唯一可碰 Apple 绑定的 crate）+ 原生视口缝（A7b：一整数句柄 + 矩形/几何/输入纯数据类型，macOS 在 `macos.rs` 内实现，空后端报不支持） | A6 已填 / A7b 视口 |
| L3 | `lightamer-gpu` | CPU 管线的 GPU 孪生，C 期占位 | C 期 |
| L3 | `lightamer-merge` | 独有合成（全景/焦点/HDR），C 期占位 | C 期 |
| L3 | `lightamer-ai` | 独有功能：全景/焦点/HDR 合成、节点 DRT、版本分支、AI | C 期 |
| L4 | `lightamer-engine` | 命令分发口（`execute` 唯一入口 + 24 条命令：A7a 13 条编辑/历史/作业 + B12′-b 7 条会话/模板（真实会话 + 备份/恢复/扫描作业 + 只读校验 + 模板）+ B13′-b2 `develop.sync`/`develop.merge`（源/剪贴板选中合并，模块/参数两颗粒）+ B1-c `render.request`/`render.cancel`（渲染作业 + 代际 latest-wins + 取消；输入/模块双注入口；渲染读库不写库）+ 草稿会话 + 作业池 + 事件；导出/导入命令后续逐条加）+ B13′-b1 真实会话落库（T5 三步 + 按需加载/LRU 64 + 盖库摘要）+ B1d-b 行带流式引擎侧（区域输入 + 超限自动转 + 落盘/保留配置 + 按字节 LRU 保留）+ B1d-c 探尺寸直流（`probe` + 按 `max_frame_bytes` 直转 + 单 `render_stream_from`，删嵌套循环） | A7a 已填 / B12′-b 会话命令 / B13′-b1 落库接线 / B13′-b2 两命令 / B1-c 渲染作业 / B1d-b 流式引擎侧 / B1d-c 直流 |
| L5 | `lightamer-mcp` | 基于引擎命令的 MCP 服务器，C 期占位 | C 期 |
| L5 | `lightamer-gpui` | 界面（gpui-kit 0.11.0 + gpui-fast 特性）：原生视口画布 + 右侧滑杆面板；双输入路径（框架回调/原生子类）→ 自有 `ViewportInput` 纯数据；只走 `execute` 与快照（A7b 已填） | A7b 已填 |
| testkit | `lightamer-testkit` | 测试套件：skip 宏 + JSONL 记录 + `IdentityModule`（恒等测试模块，B1-b 起并行拷贝）+ 只许开发依赖 + B3-2a 起跨 crate 链对照（temperature 三模块链） | A3R 已填 / B1-a 恒等模块 / B1-b 并行 |
| testkit | `lightamer-oracle` | 上游对照：darktable 模块源码逐字抽取 + 桩接口 + 小管线，只许开发依赖（B3-1b rawprepare 首用，B3-1c hotpixels，B3-2a temperature + lcms2 系统库；UP1-a..UP1-c 起四模块钉 679d594f5d；B4-1 起 demosaic 同钉 + 逐段位宽 + ISO 通道；UP1-colorin 起 colorin 同钉 + 内置 ICC 档案表 + lcms2 变换；UP2-a 起全部 164 行清单（156 个 .inc）钉 0217b5f1d5 + rawspeed b94b92bf6；B8-0 起链 lightamer-lensfun 座位〔同一静态库 + DEP 头路径，B8-3 的 lens.cc 片段用〕） | B3-1b 已填 |
| exempt | `lightamer-cli` | 命令行 + oracle 对照工具（A5 已填：`fetch`/`render`/`cmp`/`emit-xmp`/`selftest`；A6 加 `capabilities` + `apple` 默认 feature 关断 Apple 链接；A7a 加 `commands`/`run`（JSONL 喂引擎草稿会话）；B12′-b 加 `run` 会话文件（每行作业排空 + `--hold` 留会话）；B13′-b2 加 `run` 真实会话打印（文件内照片 `short:steps:cursor`）+ `bench` 计时工具（`setup`/`paste`，开发用非导入）；B1-c 加 `render-demo`（合成画面 + 私有增益模块七步演示）；B2-a 加 `decode --dump`（解码探针：字段 + 冷热计时 + `--thumb` 占位）；B2-b 加栅格 `--dump`（宽高/位深/分量/ICC）+ `--thumb O` 写盘（格式/字节/尺寸报告）；B1d-b 加 `stream-demo`（合成画面 + 私有增益/模糊模块七步演示）+ 管道关闭安静退出 + `bench` 负载门只管计时结论（可注入探针）+ hold 残留清扫；入口 `Scripts/oracle.sh`，钉点 `Scripts/oracle.lock`）+ perf 探针（A3R 挪到 `apps/lightamer-cli`）；B8-4c 加 `lens-demo`（畸变前后证据：合成网格 + GFX100S 四角） | A4b（`history dump`）/ A5 已填 / A6 已填 / A7a 已填 / B12′-b 已填 / B13′-b2 已填 / B1-c 已填 / B2-a 已填 / B2-b 已填 / B1d-b 已填 / B8-4c 已填 |
| exempt | `xtask` | 仓库维护任务：`check-i18n`（骨架，B17 启用）；`gen-iop-stubs`（解析上游 `iop_order.c` 生成夹具+桩）/`check-order-sync`（上游×夹具×桩三方比对）/`check-no-iop-names`（核心零 op 名机检）/`layers`（分层检查，A3R 加） | A2 骨架 / A3 三子命令 / A3R layers / B17 |

退役（A3R 删空壳，职责并进 `lightamer-engine`）：`dt-api`、`dt-app`、`dt-export`。

## C 和 C++ 在哪里（2026-11-29 用户裁决的边界）

产品的功能代码全是 Rust。上游（darktable 等）的 C 一行都不进产品，一律转写成 Rust。C 和 C++ 只以下面四种形式存在，新增任何一种之前先问用户：

| 在哪 | 是什么 | 进不进出厂程序 |
|---|---|---|
| `lightamer-decode` 的 `csrc/` | 包着 rawspeed 的一层薄 C++ 接口（约 1000 行）。rawspeed 本身是 C++，按钉住的提交 `b94b92bf6` 从源码编进来 | 进。解码后端（B2 定的） |
| `lightamer-lensfun`（外部库） | lensfun 0.3.4（C++ 库，只用它的 C API），按钉住的提交 `101c745e` 从源码编成静态库链入；Rust 侧只有 FFI 声明与安全封装 | 进。镜头校正后端（B8-0 定的座位，B8-4 起用） |
| `lcms2`（外部库） | 色温换算用的系统库，经 `lcms2-sys` 调用；`lightamer-color` 里只有一层薄封装 | 进 |
| SQLite（外部库） | 会话库，经 `rusqlite` | 进 |
| `lightamer-oracle` | darktable 上游模块的 C 代码按基线 `0217b5f1d5`（master，2026-12-01）逐字抽进来，只给测试用：Rust 转写和它逐像素比 | **不进**。分层表登记为 testkit，别的 crate 只能当开发依赖用它 |

所以「纯 Rust」的准确说法是：我们自己写的功能代码是 Rust；C 和 C++ 只作为外部库，和只给测试用的对照架。出处和许可见 `NOTICE`。

## A3：模块发现与分域规则

基线 = darktable 上游 `master` 提交 `0217b5f1d5`（UP2-a 换钉；顺序表夹具仍为 `dt-order-679d594f5d.json`，其内容两钉之间零改动），
具名模块 97 个（哨兵不计）。`cargo run -p xtask -- gen-iop-stubs` 从上游
`src/common/iop_order.c` 解析两张表，生成夹具与全部桩；分域规则（按序，
`xtask/src/gen_stubs.rs` 的 `assign`）：

1. T2 点过名的冻结指派（raw 7 / geom 9 / color 10 / display 9，共 35 个）；
2. raw 优先级 `< 9.0` 的进 raw（raw 管线头部）；
3. `operation_tags()` 含 `DECORATION` 的进 display；
4. tags 含 `DISTORT`/`CROPPING`/`GEOMETRY` 的进 geom；
5. `default_group()` 主标签：`COLOR`→color，`TONE`/`EFFECT`→display，
   `CORRECT`→geom，`BASIC`→display，纯 `EFFECTS`→display；
6. 无源码/无分组信息的回落 display（基线里 2 个：`mask_manager` 无分组函数，
   `colorreconstruct` 的源文件名是 `colorreconstruction.c`；结论与规则一致）。

分错的以后挪一个目录就行，发现机制不在乎目录位置。
当前分布：raw=8 geom=21 color=22 display=46（`gen-iop-stubs` 打印为准）。

纪律（PLAN §3.0）：不改封存面；新增依赖先过 A1（本波零依赖）；
核心代码零 dt op 名（机检在 A3 落）。

## 不崩溃的 lint 规则（A9 收口）

产品 crate（层表 L0–L5 共 27 个，以 `cargo xtask layers` 的 TABLE 为准）在**库目标的根部**声明六条拒绝：

```rust
#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented
)]
```

测试代码（`#[cfg(test)]` 模块）在模块内放开前三条（直接下标/切片、`unwrap`、`expect`）；`panic!`/`todo!`/`unimplemented!` 在测试里同样禁止。`lightamer-testkit` 的辅助代码按测试代码对待（该 crate 现按产品标准持有全部六条）。新 crate 一建出来就带上这几行，不等有逻辑再补。

开发工具豁免，但须在根部写明豁免哪几条与理由：`xtask` 整个 crate；`lightamer-cli` 的二进制入口（`src/main.rs`）；四个域 crate 的构建脚本（`build.rs`，panic/expect 是 cargo 报错的正常途径）。`lightamer-cli` 的库按产品 crate 对待。

检查口径（`Scripts/rust-ci-lite.sh` 每波都跑）：`cargo clippy --workspace --all-targets --locked -- -D clippy::indexing_slicing -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic -D clippy::todo -D clippy::unimplemented` 须退出 0。

## 依赖审查（TIDY-1 起走 cargo-deny）

依赖审查走仓库根 `deny.toml`（`cargo deny check`，接在 `Scripts/rust-ci-lite.sh` 原许可证检查位）；旧 `Scripts/check-licenses.sh` 已退役，政策与审计表见 `docs/LICENSE-AUDIT.md` §1。
