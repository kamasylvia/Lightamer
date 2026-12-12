# lightamer-history

照片设置（宽容读写加规范 JSON）与快照撤销栈。

- 层：L2（见 `crates/README.md` 总表 `lightamer-history` 一行；依赖方向由 `cargo xtask layers` 强制）。
- 主要入口：`PhotoSettings`（设置；`hash64` 是规范 JSON 上的 FNV-1a 缓存键；B14-0 起 `ModuleInstance.blend` 可选均匀混合设置，缺席零字节，`hash64` 自动折入；B14-2a 起混合设置带 `mode`，缺省 normal2 不落键）、`HistoryStack`（撤销步、拖拽合并、拷贝、批量应用）。
- 单独跑测试：`cargo test -p lightamer-history`。
