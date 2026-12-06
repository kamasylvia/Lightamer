# lightamer-cli

命令行与 oracle 对照工具：取包、渲染、比对、XMP 夹具、自检，外加引擎/解码/流式演示。

- 类：exempt 开发工具，不受分层约束（见 `crates/README.md` 总表 `lightamer-cli` 一行）。
- 主要入口：`lightamer-cli` 二进制（`fetch` / `render` / `cmp` / `run` / `decode --dump` / `render-demo` / `stream-demo` / `ca-demo` / `lens-demo` / `crop-demo` 等，`--help` 看全表）。
- 演示：`lens-demo --input RAW --out DIR`（B8-4c：合成网格 + GFX100S 四角畸变前后，`Scripts/rust-b8-lens-demo.sh` 一键跑）。
- 演示：`crop-demo --input RAW --out DIR`（B9-2：22 MP DNG 四裁剪变体出图，`Scripts/rust-b9-crop-demo.sh` 一键跑并断言尺寸）。
- 探针：`develop-probe --input RAW --out PNG [--with-gamma] [--with-lens] [--flip N] [--crop CX,CY,CW,CH[,N,D]] [--ashift R,LV,LH,SHEAR,F,CF,ORTHO,ASPECT,MODE,CL,CR,CT,CB]`（B9-2：`--flip` 取 0..=7 方向位，`--crop` 取归一化盒 + 可选比例对，缺省 -1/-1；B10-2：`--ashift` 取 13 段手动 cell，段数/解析/非有限值一律 usage 错）。
- 门：`cargo test --release -p lightamer-cli --test ashift_gate -- --ignored --nocapture --test-threads=1`（B10-2：22 MP 六变体整链 ±1 px 搜索门 + ROI 日志门 + 61 MP 主变体；会话库往返为常跑快测）。
- 门：`cargo test -p lightamer-cli --test default_chain`（B9-3：合成小帧默认链组成 + 转置 + 全表问答计数，常跑）。
- 门：`cargo test -p lightamer-cli --test default_gate -- --ignored`（B9-3：61 MP 引擎默认导出对基线 ×2 + 引擎几何对探针，需样张与内存线，单线程）。
- 单独跑测试：`cargo test -p lightamer-cli`。
