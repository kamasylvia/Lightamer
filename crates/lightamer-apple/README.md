# lightamer-apple

Apple 边界：工作区唯一可碰 Apple 框架的 crate（macOS 探针/空后端双实现）。

- 层：L3（见 `crates/README.md` 总表 `lightamer-apple` 一行；依赖方向由 `cargo xtask layers` 强制；边界规则见 `docs/APPLE-BOUNDARY.md`）。
- 主要入口：`capabilities()`（能力表，纯数据）、`Backend` / `Capabilities`（对外无框架类型）。
- 单独跑测试：`cargo test -p lightamer-apple`。
