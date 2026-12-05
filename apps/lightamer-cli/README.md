# lightamer-cli

命令行与 oracle 对照工具：取包、渲染、比对、XMP 夹具、自检，外加引擎/解码/流式演示。

- 类：exempt 开发工具，不受分层约束（见 `crates/README.md` 总表 `lightamer-cli` 一行）。
- 主要入口：`lightamer-cli` 二进制（`fetch` / `render` / `cmp` / `run` / `decode --dump` / `render-demo` / `stream-demo` / `ca-demo` / `lens-demo` 等，`--help` 看全表）。
- 演示：`lens-demo --input RAW --out DIR`（B8-4c：合成网格 + GFX100S 四角畸变前后，`Scripts/rust-b8-lens-demo.sh` 一键跑）。
- 单独跑测试：`cargo test -p lightamer-cli`。
