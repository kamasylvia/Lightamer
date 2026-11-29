# lightamer-sysmem

管线缓冲的字节预算：硬上限，超限是错。

- 层：L0（见 `crates/README.md` 总表 `lightamer-sysmem` 一行；依赖方向由 `cargo xtask layers` 强制）。
- 主要入口：`Budget`（上限）、`Grant`（RAII，drop 归还）、`SharedGrant`（`Arc` 授权，随画面走）。
- 单独跑测试：`cargo test -p lightamer-sysmem`。
