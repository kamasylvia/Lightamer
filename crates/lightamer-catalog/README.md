# lightamer-catalog

会话包：磁盘目录布局、SQLite 库、单写者锁，外加照片登记与历史写路径。

- 层：L3（见 `crates/README.md` 总表 `lightamer-catalog` 一行；依赖方向由 `cargo xtask layers` 强制）。
- 主要入口：`create_session` / `open_session` / `close_session`（建/接/关会话）、`CatalogError`（全部失败面）。
- 单独跑测试：`cargo test -p lightamer-catalog`。
