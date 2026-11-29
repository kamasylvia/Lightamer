# lightamer-testkit

测试套件：skip 宏、JSONL 记录、恒等模块、RAW 样片加载。

- 类：testkit，只许作开发依赖（见 `crates/README.md` 总表 `lightamer-testkit` 一行；`cargo xtask layers` 拒绝它作普通依赖）。
- 主要入口：`skip!`（缺条件早退并记 JSONL）、`IdentityModule`（恒等测试模块）、`RawSample`（RAW 样片加载器）。
- 单独跑测试：`cargo test -p lightamer-testkit`。
