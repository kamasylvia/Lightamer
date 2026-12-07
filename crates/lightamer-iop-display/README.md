# lightamer-iop-display

显示段模块：43 个桩（`src/modules/*/mod.rs`），`build.rs` 扫描自动发现（`rgbcurve` B11-1 转真，`rgblevels` B11-2 转真，`tonecurve` B11-3 转真，描述表见 `src/modules/rgbcurve/mod.rs` / `src/modules/rgblevels/mod.rs` / `src/modules/tonecurve/mod.rs`）。

- 层：L1（见 `crates/README.md` 总表 `lightamer-iop-display` 一行；依赖方向由 `cargo xtask layers` 强制）。
- 主要入口：`MODULES`（描述表）、`IMPLEMENTED`（已实现表）、`lookup_implemented`（按 id 查实现；桩与未知返回 `None`）。
- 已填像素：`highlights`（B3 首用）、`exposure`（B8-2：手动曝光 + 去闪烁 + 黑电平 + 双补偿开关 + 按图默认值）、`rgbcurve`（B11-1）、`rgblevels`（B11-2）、`tonecurve`（B11-3）；其余仍是桩。
- 单独跑测试：`cargo test -p lightamer-iop-display`。
