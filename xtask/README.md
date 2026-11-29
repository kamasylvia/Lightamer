# xtask

仓库维护任务：i18n 键、顺序夹具/桩生成、三方比对、名称机检、分层、Apple 边界。

- 类：exempt 开发工具，不受分层约束（见 `crates/README.md` 总表 `xtask` 一行；分层表按包名登记）。
- 主要入口：`cargo xtask <check-i18n | gen-iop-stubs | check-order-sync | check-no-iop-names | layers | check-apple-boundary>`。
- 单独跑测试：`cargo test -p xtask`。
