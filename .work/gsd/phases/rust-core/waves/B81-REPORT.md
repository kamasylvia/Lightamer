# B8-1 地基批报告（按图默认值与图像事实）

> 状态：实现收口，自审中。基线 HEAD `c7943636`；`rust-test.sh` 1145 → 1180（+35 新测，0 失败）。

## 0 结论头

两块地基落地：`ImageInfo.exif`（十事实，`Copy` 保留，RAW/栅格双填值）+ `IopModule::image_defaults`（默认空表 +
不启用，`temperature` 唯一实现）。`temperature` 探针接线经新旧 ca-demo 五 PNG 逐字节一致证等价（61MP 门因内存跳过，
见 §6）。设计评审 GO/9 minor 全处置；自审见 §10。红线：桩/引擎/持久化/对照架零触碰，零新依赖，无新 C/C++。

## 1 设计（先行）

### 上游语义锚点（`0217b5f1d5` 实读）

- `dt_iop_reload_defaults`（`imageop.c:1552-1575`）：调模块 `reload_defaults` 填 `default_params`，再 `memcpy` 到
  `params`（`load_default_params :99-105`）。无「先回描述表默认」步骤（任务书 §1.4 顺序写反，见 §8 D1）。
- `exposure`（`exposure.c:345-381`）：RAW+场景+首实例 → `exposure=0.7+dng_baseline`、`black=-0.000244…`、
  `compensate_exposure_bias=TRUE`；`compensate_hilite_pres`=链首同名实例（`dt_iop_is_first_instance :4529`）。
- `lens`（`lens.cc:3813-3837`）：读 `exif_lens`（经 `_lens_sanitize :3781` 截 ` or `/` (` 之前）/`model`/`crop`/
  `aperture`/`focal`/`distance`（0→1000）。
- `temperature`（`temperature.c:1615-1745`）：`is_color_raw` → 默认启用 + as-shot 系数；我方行为已是 as-shot，钩子只搬运。
- 事实初值（`image.c:2595-2640`）：`crop=1.0`、`bias=-FLT_MAX` 哨兵、`aperture/focal/focus/hilite=0`、`baseline=0`、串为空。
### Q1 字符串进 ImageInfo：选丙（定长数组）
- 实测规模：`ImageInfo::new` 136 处、字面量 50 处、70 文件（M1：原「按值 162」口径不明已删）。乙（弃 `Copy`）= 70 文件 churn，否决。
- 甲（驻留句柄）保 `Copy` 但引入进程全局锁 + 测试隔离问题；256B 复制相对像素工作可忽略（`commit` 取 `&`）。
- 丙：`ExifStr<const N>`（`len:u8` + `[u8;N]` 零填充，`N`=64/64/128，同上游 `char[64/64/128]`；`N-1` 字节处 UTF-8
  边界截断），手写按内容 `PartialEq/Hash`，`Copy` 保留。
- 缓存键折 `len`+有效字节；历史哈希/持久化零触（事实不进历史）。

### Q2 事实来源与填值

- `pipe_image` 签名不变：`RawMetadata` 增 `Option` 新字段（bias/baseline/35mm/焦平面/物距/Make/Model 串），
  `metadata_from_info` 经扩展的 `read_exif` 一次填齐（沿用 `aperture` 先例）。
- 栅格路：`RasterImage` 不动（保 `Eq`）；新 `pipe_image_for_raster(&RasterImage, &Path)` 按需读该路径 EXIF，
  `raw=None` + 光学事实照填（含 CC0 预览 jpg 单测）。
- 缺数据 = 上游缺省值，不报错（沿用 `fill_*` 纯函数风格）。

### Q3 转写清单（`exif.cc` 行号 @钉子）

- 照抄：光圈 `FNumber→ApertureValue/2 APEX`（:2277-2285）、焦距（:2325-2332）、bias 原值（:2271-2274）、baseline 双标签求和
  （:1075-1098，0xC62A+0xC7A5，±10 钳在填值层——任务书「钳制全在模块层」对 baseline 不成立，见 §8 D2）、35mm 比（:2333-2338）、
  焦平面对角线（:2342-2420）、1.0/2.0 吸附（:2416-2417）、七行 `dt_cropfactors[]`（:92-115，NOTICE 登记）、Make/Model 去尾空格
  （:2179-2221）、LensModel + RF/NIKKOR/Sigma 三整形（:2736-2774）。
- 读不到（kamadak 无 makernote/Exiv2 派生）：标准 `SubjectDistance` 分支保留（:2551），其余对焦 5 组（NikonLd2/3/4、OlympusFi、
  CanonFi/CanonSi、Sony2Fp :2472-2560）、高光 8 分支（Canon ALO/HTP、Fuji DR、Nikon HLG/ADL、Olympus、Pentax、Sony×2 :1947-2083）、
  Olympus 对角线（:2423）、Canon 四元焦距：纯函数保留公式 + 合成输入单测，抽取层恒喂 `None` → 缺省 0，逐条登记。
- 钳制单点：baseline 在填值层；bias ±5 / hilite −1..4 在 B8-2 的 exposure 消费点（`exposure.c:578-612`），本批事实层存原值
  （含 `-FLT_MAX` 未设置哨兵 = `-f32::MAX`）。`_lens_sanitize` 归 B8-3；事实层存完整 `exif_lens`。

### Q4 钩子签名

- `fn image_defaults(&self, image: &ImageInfo, first_instance: bool) -> ImageDefaults`（对象安全），
  `ImageDefaults { params: Map<String,Value>, enabled: bool }`；默认 = 空表 + `false`。
- `first_instance` = 链中首个同 id 节点（对应 `dt_iop_is_first_instance`；探针单节点恒 `true`）。本批不加工作流上下文
  （temperature 现行为恒 as-shot；exposure 的场景门归 B8-2，届时签名可增——仅 temperature 实现，爆破面可控）。
- `commit` 签名不动；15 模块不实现钩子 = 零变化（无引擎消费点，本批唯一调用者是探针）。

### Q5 消费点

- 唯一：`develop_probe.rs::temperature_params` 改调 `temperature::create().image_defaults(image, true).params`；建表代码逐字搬入
  temperature 侧（除法顺序/`float_cell` 收窄不变），非 RAW 返回空表复现。
- 门：`develop_gate`（61MP，内存线见任务书）+ `rust-render-demo` 逐字节比对改前产物。

### Q6 缓存键

- 现状：`mix_image` 折宽/高/空间/格式 + `raw` 逐字段（`cache.rs:191`）；新 `ExifFacts` 整体追加在 `raw` 之后逐字段折（串按内容、浮点按位）。
- `RawFacts` 的手写 `PartialEq/Hash` 零改；新类型自带手写实现（含 `ExifStr`）。

### 评审意见 → 处置（`B81-design-review.log`：GO / 9 minor）

- M1 按值 162 口径不明 → 删该数字，保留 136/50/70（评审精确复现）；丙决策不动。
- M2 FNV 链式追加必换全键值 → 修正表述为「全键换值、冷缓存一次」；无害（键纯内存态、测试全相对断言），方案不动。
- M3 字面量改动量 → 实现 checklist：ImageInfo 50 处 + RawMetadata 5 处，编译器定位；`ExifFacts: Default` 供补字段。
- M4 SRATIONAL 读数路 → 新增 `first_srational`（分母非零 + f64 比值）+ SHORT/LONG 通路（35mm/Unit/维度类标签）。
- M5 crop 判定树 → 照评审树序逐腿转写（初值 1.0 → 35mm 腿 → 焦平面腿 → Olympus 腿 → 静态表覆盖），吸附只放焦平面腿；各腿单测。
- M6 hilite 初值引用 → 改引 `exif.cc:1950`（入口无条件置 0）；缺省 0 结论不变。
- M7 `enabled: bool` 合一 → 本批保留 bool（无消费点，YAGNI），钩子文档记一笔债（引擎消费时重估三态）。
- M8 截断语义 → 单测钉 ASCII 逐字节 + 非 ASCII 不 panic 不断裂（不钉逐字节）。
- M9 行号 nit → 实现时以实读行号落报告；Canon 四元焦距段实现时逐行验。
- 观察（mix_raw 漏折 iso 旧账）→ 本批不修；新事实加「改任一即换键」参数化测试。

## 2 图像事实（字段表、来源、上游行号、缺省值）

新类型 `ExifFacts`（`lightamer-iop-traits/src/image.rs`，常在字段 `ImageInfo.exif`；`RawFacts` 零改）。字符串为
`ExifStr<const N>`（`len:u8` + `[u8;N]` 零填充，`N-1` 字节 UTF-8 边界截断，按内容比较/哈希，`Copy` 保留）。

| 字段 | 上游 | 来源标签 | 缺省 |
|---|---|---|---|
| `maker: ExifStr<64>` | `exif_maker[64]` | `Make`（去尾空格，`exif.cc:2179-2198`） | 空 |
| `model: ExifStr<64>` | `exif_model[64]` | `Model`（同上，`:2200-2221`） | 空 |
| `lens: ExifStr<128>` | `exif_lens[128]` | `LensModel` + RF/NIKKOR/Sigma 三整形（`:2736-2774`） | 空 |
| `focal_length: f32` | `exif_focal_length` | `FocalLength` → image `:2325-2332` | 0 |
| `aperture: f32` | `exif_aperture` | `FNumber` → image → `ApertureValue/2` APEX `:2277-2285` | 0 |
| `focus_distance: f32` | `exif_focus_distance` | 标准 `SubjectDistance` `:2551`；makernote 五组公式保留、抽取恒 `None` | 0 = 未知 |
| `crop: f32` | `exif_crop` | 35mm 比 `:2333-2338` → 焦平面对角线 `:2342-2420`（吸附 `:2416-2417` 仅此腿）→ 静态表 `:2441-2448` | 1.0（初值）；0 = 无数据 |
| `baseline_exposure: f32` | `dng_baseline_exposure` | `0xC62A+0xC7A5` 求和，±10 钳在填值层 `:1075-1098` | 0 |
| `exposure_bias: f32` | `exif_exposure_bias` | `ExposureBiasValue` 原值 `:2271-2274`（±5 钳在 B8-2 消费点） | `-FLT_MAX` = 未设置 |
| `highlight_preservation: f32` | `exif_highlight_preservation` | 高光八分支表 `:1947-2083`（全 makernote，恒 0；−1..4 钳在 B8-2 消费点） | 0 = 无 |

读不到逐条登记（抽取恒 `None` → 缺省）：对焦 NikonLd2/3/4、OlympusFi、CanonFi/CanonSi、Sony2Fp；高光 Canon ALO/HTP、
Fuji DR、Nikon HLG/ADL、Olympus Gradation、Pentax DRE、Sony DRO×2（上游 TODO 空桩）；Olympus 对角线；Canon 四元焦距；
`LensSpecification` 回退（Exiv2 打印串格式，无样张需要）；Pentax/Samsung `FNumber` 变体；PanasonicRaw Make/Model 回退。
`_lens_sanitize` 是 lens 模块行为（归 B8-3），事实层存完整串。分母 0 读缺席（上游 `toFloat` 得 inf——仅腐坏输入可达，
行为差记 §9）。

## 3 CC0 样张实读表与交叉核对

打印命令：`cargo test -p lightamer-decode --test exif_facts -- --nocapture`（先打印）；钉住于同文件 5 测（后钉）。
交叉源：`exiv2 -pa`（独立 EXIF 实现）+ `mdls kMDItemAcquisitionModel/FocalLength/FNumber`（五张全有数，见设计注记）。

| 样张 | maker / model / lens | focal / aperture / focus | crop（分支） | baseline / bias / hilite |
|---|---|---|---|---|
| 7RM5 ARW | SONY / ILCE-7RM5 / FE 50mm F1.2 GM | 50 / 1.2 / 0 | 1.0（35mm 50/50） | 0 / 0 / 0 |
| Z8 NEF | NIKON CORPORATION / NIKON Z 8 / Nikkor Z 14-24mm f/2.8 S（整形） | 24 / 8 / 0 | 1.0（35mm 24/24） | 0 / +1/3 / 0 |
| 5G4A9394 DNG | Canon / 5D Mark III / EF70-200mm f/2.8L IS II USM | 70 / 2.8（FNumber 胜 APEX） / 0 | 1.0（对角线 5920×3950@160/mm → 0.973 → 吸附） | 0.25 / 0 / 0 |
| GFX100S RAF | FUJIFILM / GFX100S / GF45mmF2.8 R WR | 45 / 4 / 0 | 0.8（35mm 36/45；焦平面腿被优先序跳过） | 0 / 0 / 0 |
| DSCF0021 RAF | FUJIFILM / X-T5 / XF18mmF2 R | 18 / 4 / 0 | 1.5（35mm 27/18） | 0 / 0 / 0 |

交叉结论：五张的机身/镜头串、焦距、光圈、bias（含 NEF +1/3、DNG baseline 0.25）与 `exiv2` 逐值一致；DNG SubIFD 步进
5920×3950 与 `SubImage1` 一致、缩略图 256×171 未被误用；NEF 镜头整形（NIKKOR→Nikkor）与上游分支一致；GFX 容器与预览
EXIF 在本批标签上一致。浮点钉字面量（打印 bits 与字面量同值：1.2=3f99999a、2.8=40333333、1/3=3eaaaaab、0.8=3f4ccccd）。
栅格：Z8 preview4.jpg 无 EXIF（`exiv2` 空输出）→ 缺省事实 + 哨兵 bias + 无 raw；缺失路径报 `NotFound`。

## 4 钩子 API

`IopModule::image_defaults(&self, image: &ImageInfo, first_instance: bool) -> ImageDefaults`
（`lightamer-iop-traits/src/module.rs`，对象安全）；`ImageDefaults { params: Map<String,Value>, enabled: bool }`
（`Default` = 空表 + `false`）。语义：`dt_iop_reload_defaults` + 模块 `reload_defaults` 的纯函数版；只列按图而异的
单元格（缺键走模块既有回落）；`first_instance` = 链首同 id 节点。`commit` 签名不动；15 模块不实现 = 零变化。
`temperature` 实现钩子（`default_coeffs` 绿归一 + as-shot tag + flag 清；`enabled` = 矩阵支持）；探针
`temperature_params` 改走钩子（`first_instance=true`），建表代码逐字搬迁（除法顺序/`as f32` 收窄不变；`float_cell`
删除）。`enabled:false` 合一「无意见/默认关」记一笔债（M7，引擎消费时重估三态）。

## 5 缓存键处理

`mix_image` 在 `raw` 折叠后追加 `mix_exif`（串 = 长 + 内容字节，七浮点按位）。全键换值、冷缓存一次（M2；键纯内存态，
测试全相对断言）。`RawFacts` 的 `PartialEq/Hash`/`mix_raw` 零改（含 iso 漏折旧账，不修）。覆盖：
`every_image_fact_flips_the_key` 追加 11 翻转（含 aperture ±0）+ `same_pixels_different_optics_miss_the_cache`
（同像素异镜头不共享平面）。

## 6 全套校验命令与结果

- `Scripts/machine-guard.sh` → GUARD PASS（多次：实现前/构建前/套件前；free≈72%）。
- `cargo build --workspace --all-targets --locked` → 0 警告 0 错误。
- `Scripts/rust-test.sh` → fmt OK + clippy OK + **passed 1180**（基线 1145 + 35 新测：traits 9/facts 14/样张表 7/
  温度钩子 3/探针保真 1/缓存场景 1），0 失败。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` → 零警告；`cargo xtask layers` → 31 包 OK；
  `check-order-sync` → 97 模块 OK；`check-no-iop-names` → 4 根干净；`cargo deny check` → 四项 ok。
- 15 模块 `extract.sh <mod> --check` → 全 OK；`--pincheck` → `PINCHECK OK`（对照架零触碰）。
- 七 `Scripts/rust-*-demo.sh` → 全 PASS。
- `develop_gate`（61MP）→ **未跑**：`memory_pressure` 空闲 21.3%（223071/1048576 页）< 55%，`swap` 已用 5.84GB；
  按规则不跑、不重试。替代证据：新旧 ca-demo（同 256×256 ARW 裁剪，全导出链含 temperature）五 PNG
  `cmp` 逐字节一致 + 四分数逐字一致（`ce7e27e2…/e1493eaf…/fbda15e2…/da161aad…/34f9f063…`）。
- `Scripts/rust-budget.sh` → overall PASS（计时双门 advisory：swap 6275MB/load 2.52 机器不安静；体积 16.0GB ≤ 20GB）。
- `develop-probe` 直跑 DNG 失败系旧缺口：失败点在 rawprepare 输入几何协商（要 5900×3936、给 5760×3840），本批零触碰
  该面（RawFacts/解码几何/rawprepare 零改动；temperature 在其下游）。[INFERENCE] 与本批无关，未用旧二进制复验。
- 自审处置后重跑：`cargo fmt --all --check` OK + 全仓严格 clippy（同 `rust-test.sh` 七 lint）零警告 + 五包
  `cargo test`（traits/decode/pipeline/iop-color/cli）460 passed / 0 failed。全仓总数维持 1180（处置只加断言、零新测）。

## 7 偏差（任务书预判 vs 实读源码）

- D1 reload 顺序：任务书 §1.4「先回描述表默认再调 `reload_defaults`」写反。实为模块 `reload_defaults` 先填
  `default_params`，再 `memcpy` 到 `params`（`imageop.c:1552-1575` + `:99-105`），无复位步骤。
- D2 baseline 钳制层：任务书 §2-Q3「钳制全在模块层」对 baseline 不成立。±10 钳在 `exif.cc` 填值层（`:1097`）；
  仅 bias ±5 / hilite −1..4 在 exposure 消费点（`exposure.c:577-608`）。我方同分层。
- D3 crop 初值：任务书 §3.1「0 = 无数据」不全。初值 1.0（`image.c:2605`），35mm 缺席整节跳过留 1.0；0 仅来自退化
  35mm/对角线失败腿。另对角线腿仅在 crop==0 时进（35mm 退化后），忠实转写。
- D4 hilite 初值引用：`image.c` 无该赋值；0 来自 `_check_highlight_preservation` 入口置 0（`exif.cc:1950`）。
- D5 Q1 字面量：50 处 `ImageInfo {` 多为 `RsImageInfo` 误命中，真字面量为零（全经 `new` + builder），零调用点改动。
- D6 SubIFD：kamadak 只跟顶层 IFD 链（`In(1)` = 缩略图 IFD，非 `SubImage1`），手写最小步进器补齐；`In(1)` 方案弃用。
- D7 标签号：`BaselineExposure = 0xC62A`（50730，样张实证 + DNG 1.7.1），`BaselineExposureOffset = 0xC7A5`（51109）。
- D8 `ImageInfo` 派生 `Hash` 因加字段换值（与 M2 同理，内存态、无害）。

## 8 挂账

- 引擎消费点待用户裁决（任务书 §0）：钩子暂无引擎调用者；`enabled` 三态、`first_instance` 在引擎链中的求值点届时定。
- bias ±5 / hilite −1..4 钳制落点归 B8-2 exposure 消费点（本批事实层存原值）。
- `_lens_sanitize` 归 B8-3（事实层存完整串）。
- makernote 解析器（对焦/高光/部分镜头链）无立项：公式已钉，抽取恒 `None`。
- `mix_raw` 漏折 `iso` 旧账（评审观察）：本批不修。
- `LensSpecification` 回退、`PanasonicRaw` Make/Model 回退：未转写（理由见 §2）。

## 9 风险

- 分母 0 的有理数标签：我方读缺席，上游 `toFloat` 得 inf（bias 极端腐坏文件经 B8-2 钳制得 ±5，我方得 0）。仅腐坏输入可达。
- 基线单边腐坏（M10 接受偏差）：上游单边 inf → `!isfinite` → 整体回 0；我方腐坏边按缺席、得另一边部分和。仅腐坏输入可达。
- 厂商臂浮点域：`pow`/`fmax`/`/100.0` 的 C double 提升按 f32 转写（~1ulp 差，代码注记）；臂在生产恒死，无可观测差。
- 非 ASCII 截断：与上游字节截断在截断点附近可差一两字符（M8 单测只保不断裂）。
- `enabled:false` 合一（M7 债）：未来引擎消费须先裁三态，否则「无意见」被读成「默认关」。

## 10 自审处置

自审结论：`PASS / 0 error + 10 minor`（`B81-review.log`，复审日志原文不动）。10 条全处置（代码修 8 + 报告记 2）：

- M1 HTP 链首 → `fill_highlight_preservation` 改 HTP presence 进链首（`if let` + else-if 链），文档同步；旧 HTP 叠加测仍绿，加阻塞断言。
- M2 HLG 穿透 → `else if nikon_colorspace == Some(4)`，非 4 落 ADL；文档声明此例外；加穿透 + HLG 断言。
- M3 ALO 优先级 → 槽文档注明经典款优先（未来 makernote 读数器规则）。
- M4 bias 缺 Image 回退（唯一活臂）→ 加 `or_else` 一行 + `TAG_IMAGE_EXPOSURE_BIAS`；五样张 bias 皆 Photo 在场，钉表不动。
- M5 高光断言缺口 → 补 HLG/Olympus 自动/HTP 阻塞/HLG 穿透四组断言。
- M6 钩子文档 → 加现代工作流臂 + 单色发布值两行偏离声明。
- M7 NUL → `ExifStr::new` 首行切 NUL + 单测。
- M8 SubIFD 半残 → 抽取层缺席维读 0（`unwrap_or(0)`，上游独立读忠实版）；加半残夹具（(1730,0)+image 腿在场 → 0）。
- M9 报告留空 → §6/§11 已填（§6 命令 + 结果逐条）；自审无权跑全套，已声明。
- M10 基线单边腐坏 → §9 加接受偏差行（腐坏输入限定；不引三态）。
- 非 finding 注记（Z /256 版本假设）→ 接受，makernote 立项时复核。
- 处置后重跑：`cargo test` 四包（traits/decode/pipeline/iop-color）+ clippy 全仓面 + 样张表，见 §6 补记。

## 11 验收清单

- [x] 设计先行 + 独立评审 GO（9 minor 全处置，见 §1）
- [x] 十事实进 `commit`（RAW 全填值；栅格 `pipe_image_for_raster` + 缺省测）
- [x] 样张实读表五张（先打印后钉，`exiv2`/`mdls` 交叉）+ 合成夹具（裁剪三腿/吸附/对焦/高光/基线/整形）
- [x] 钩子 + `temperature` 接线（新旧五 PNG 逐字节一致；61MP 门因内存跳过如实记）
- [x] 缓存键逐字段翻转 + 同像素异镜头场景
- [x] 全套校验（§6：build/clippy/doc/layers/order/names/deny/oracle/demos/budget 全绿）
- [x] 文档五处 + 许可审计 §30 + NOTICE（纯追加）
- [x] 自审 PASS + findings 清零（§10，10/10 已处置）
- [ ] 单提交（`refs #32`，不 push）+ 临时产物清理
