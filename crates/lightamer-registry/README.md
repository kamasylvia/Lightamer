# lightamer-registry

描述聚合：四域 `MODULES` 表拼成注册表，按标识查，raw/jpg 默认顺序链。

- 层：L2（见 `crates/README.md` 总表 `lightamer-registry` 一行；依赖方向由 `cargo xtask layers` 强制）。
- 主要入口：`all_descs`（全部描述）、`raw_chain` / `jpg_chain`（管线顺序）、按 id 跨四域查实现（桩与未知返回 `None`）。
- 单独跑测试：`cargo test -p lightamer-registry`。
