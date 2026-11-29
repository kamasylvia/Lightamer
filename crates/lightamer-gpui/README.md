# lightamer-gpui

界面：原生视口画布加右侧滑杆面板（gpui-kit；只走引擎 `execute` 与快照）。

- 层：L5（见 `crates/README.md` 总表 `lightamer-gpui` 一行；依赖方向由 `cargo xtask layers` 强制）。
- 主要入口：`ViewportInput`（自有指针事件纯数据）、`convert_platform_input` / `convert_native_input`（框架回调/原生子类的两条纯转换）。
- 单独跑测试：`cargo test -p lightamer-gpui`。
