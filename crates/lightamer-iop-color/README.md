# lightamer-iop-color

颜色模块：22 个桩（`src/modules/*/mod.rs`），`build.rs` 扫描自动发现。

- 层：L1（见 `crates/README.md` 总表 `lightamer-iop-color` 一行；依赖方向由 `cargo xtask layers` 强制）。
- 主要入口：`MODULES`（描述表）、`IMPLEMENTED`（已实现表）、`lookup_implemented`（按 id 查实现；桩与未知返回 `None`）。
- 已填像素：`temperature`（B3-2a；其余仍是桩）。
- 单独跑测试：`cargo test -p lightamer-iop-color`。
