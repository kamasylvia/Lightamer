# lightamer-cli

命令行与 oracle 对照工具：取包、渲染、比对、XMP 夹具、自检，外加引擎/解码/流式演示。

- 类：exempt 开发工具，不受分层约束（见 `crates/README.md` 总表 `lightamer-cli` 一行）。
- 主要入口：`lightamer-cli` 二进制（`fetch` / `render` / `cmp` / `run` / `decode --dump` / `render-demo` / `stream-demo` / `ca-demo` / `lens-demo` / `crop-demo` 等，`--help` 看全表）。
- 会话子命令：`session new/open/close/verify/backup/restore` + `template save`（与引擎命令一一对应，一次一行；`close/verify/backup/save`
  用 `--path` 定位会话＝打开、执行、关闭；多行确定性流程走 `run --file`）。`session verify` 在报告含至少一条 `error` 级发现时退出 1（stderr 一行说明，打印的三行不变；`info`/`warning` 不改退出码；`run --file` 的退出码只看行失败）。
- 演示：`ca-demo --input RAW --out DIR [--crop X,Y,W,H]`（B7：CC0 Z8 NEF 固定裁剪 CA 前后对比五 PNG，两遍逐字节）。测试按需跑：`cargo test -p lightamer-cli --test ca_demo -- --ignored --nocapture`。
- 演示：`lens-demo --input RAW --out DIR`（B8-4c：合成网格 + GFX100S 四角畸变前后，`Scripts/rust-b8-lens-demo.sh` 一键跑）。
- 演示：`crop-demo --input RAW --out DIR`（B9-2：22 MP DNG 四裁剪变体出图，`Scripts/rust-b9-crop-demo.sh` 一键跑并断言尺寸）。
- 演示：`ashift-demo --input RAW --out DIR [--evidence DIR]`（B10-3：24 MP RW2 原图 / 旋转 2° / 竖移 0.2 / 竖移后裁剪四变体，`Scripts/rust-b10-ashift-demo.sh` 一键跑、断言手算尺寸与两遍逐字节；`--evidence` 另写 8 位缩略图与 800 px 局部裁切对）。
- 演示：`curve-demo --input RAW --out DIR [--evidence DIR]`（B11-5：22 MP DNG 原图 / rgbcurve / rgblevels / tonecurve / 三件齐开五变体，两遍逐字节；`--evidence` 另写 8 位缩略图）。测试按需跑：`cargo test -p lightamer-cli --test curve_demo -- --ignored --nocapture`。
- 演示：`blend-demo --input RAW --out DIR [--evidence DIR]`（B14-0b：22 MP DNG 曝光不透明度 0/50/100 三变体 + 禁用/缺席直通对字节同，两遍逐字节；`--evidence` 另写 8 位缩略图）。测试按需跑：`cargo test -p lightamer-cli --test blend_demo -- --ignored --nocapture`。
- 演示：`mask-demo --input RAW --out DIR [--evidence DIR]`（B14-1c-d：22 MP DNG 四个形状 + 七个 flexi 算子 + 输出反转/组不透明度 0.6，共 13 个蒙版帧与 13 张整幅蒙版平面，逐帧对自身平面自洽〔m=1 等于无蒙版曝光、m=0 等于原图〕，`Scripts/rust-b14-mask-demo.sh` 两遍逐字节；`--evidence` 另写 13 张 8 位前/后/蒙版对照条）。
- 探针：`develop-probe --input RAW --out PNG [--with-gamma] [--with-lens] [--flip N] [--crop CX,CY,CW,CH[,N,D]] [--ashift R,LV,LH,SHEAR,F,CF,ORTHO,ASPECT,MODE,CL,CR,CT,CB] [--rgbcurve R;G;B;T;A;P[;C]] [--rgblevels MODE;TRIPLET[;TRIPLET;TRIPLET];P] [--tonecurve L;A;B;T;M;U;P] [--exposure EV] [--blend MOD:OPACITY[:MODE] ...] [--mask-circle CX,CY,R,B ...] [--mask-gradient AX,AY,ROT,COMP,CURV,LINEAR ...] [--mask-ellipse CX,CY,RX,RY,ROT,B,PROP ...] [--mask-path NODES ...] [--mask-parametric RANGES ...] [--mask-op NAME] [--mask-invert-output] [--mask-opacity V]`（B9-2：`--flip` 取 0..=7 方向位，`--crop` 取归一化盒 + 可选比例对，缺省 -1/-1；B10-2：`--ashift` 取 13 段手动 cell，段数/解析/非有限值一律 usage 错；B11-1：`--rgbcurve` 取三通道 `x:y` 节点组 + 三插值码 + 联动开关 + 保持颜色码 + 可选补偿开关，插在 `colorin` 之后；B11-2：`--rgblevels` 取 `LINK`（1 组三元组）/`IND`（3 组）+ 黑/灰/白三元组 + 保持颜色码 0..=6，插在 `rgbcurve` 之后、无则紧跟 `colorin`，退化三元组一律 usage 错；B11-3：`--tonecurve` 取三通道 `x:y` 节点组 + 三插值码 + 联动模式 0..3 + unbound 开关 + 保持颜色码 0..6，插在 `rgblevels` 之后、无则紧跟 `colorin`，非法一律 usage 错；B14-0b：`--exposure` 取 EV（手动曝光，插在 `flip` 之后），`--blend` 取模块、0–100 不透明度与可选模式名（B14-2b：`MOD:OPACITY[:MODE]`，模式缺省 `normal2`、只认 `BlendMode` 线上名；可重复，末胜；格式/域外/非有限在 CLI `parse_blend` 报 usage 错〔退出码 2〕，未知模块/无混合声明/不在链上在 `develop_probe::apply_blends`（`run()` 层）报 `util::Error`，经 `From` 落成 usage 形态〔退出码 2〕；B14-1c-c-2：`--mask-parametric` 取 `in:P0,P1,P2,P3[;out:P0,P1,P2,P3]`（L/100 分数，至少一个量程，同侧重现 last-wins）。
- 门：`cargo test --release -p lightamer-cli --test ashift_gate -- --ignored --nocapture --test-threads=1`（B10-2：22 MP 六变体整链 ±1 px 搜索门 + ROI 日志门 + 61 MP 主变体；会话库往返为常跑快测；B10-3：61 MP 旋转+竖移链门、A7R IV EXIF 8 翻转+ashift 链门、22 MP 引擎实例对探针逐字节门）。
- 门：`cargo test --release -p lightamer-cli --test ashift_gate -- --ignored --nocapture --test-threads=1 ashift_engine_export_61mp`（ASH61：61 MP 引擎路——设置里的 `ashift` 实例经引擎对探针链逐字节，rot3 与 rot 2°+竖移两条；按 61 MP 内存线择机跑，线关打印 `SKIPPED below memory line` 不跑）。
- 门：`cargo test -p lightamer-cli --test default_chain`（B9-3：合成小帧默认链组成 + 转置 + 全表问答计数，常跑）。
- 门：`cargo test -p lightamer-cli --test default_gate -- --ignored`（B9-3：61 MP 引擎默认导出对基线 ×2 + 引擎几何对探针，需样张与内存线，单线程）。
- 门：`cargo test --release -p lightamer-cli --test mask_gate -- --ignored --nocapture --test-threads=1`（B14-1a/1b/1c：22 MP 蒙版整链门；B14-1c-c-2 的 `parametric_matches_baseline`（highlight / shadow / circle∩highlight）与 `mask_engine_parametric_export_matches_probe` 需要钉版基线二进制与 CC0 样张，单线程）。
- 单独跑测试：`cargo test -p lightamer-cli`。
