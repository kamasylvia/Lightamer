# lightamer-iop-geom

几何模块：21 个桩（`src/modules/*/mod.rs`），`build.rs` 扫描自动发现。

- 层：L1（见 `crates/README.md` 总表 `lightamer-iop-geom` 一行；依赖方向由 `cargo xtask layers` 强制）。
- 主要入口：`MODULES`（描述表）、`IMPLEMENTED`（已实现表）、`lookup_implemented`（按 id 查实现）。
- 现状：18 个桩 + 3 个已实现（`cacorrect`，B7-2：拜耳 RAW 色差校正全转写；`cacorrectrgb`，B7-3：RGB 域色差校正全转写；`lens`，B8-4a：Lensfun 畸变/TCA/暗角校正 + 手动暗角全转写）。
- 单独跑测试：`cargo test -p lightamer-iop-geom`。
