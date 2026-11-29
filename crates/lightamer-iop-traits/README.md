# lightamer-iop-traits

模块契约与共用词表：描述、模块 trait、错误、像素视图、按行并行。

- 层：L0（见 `crates/README.md` 总表 `lightamer-iop-traits` 一行；依赖方向由 `cargo xtask layers` 强制）。
- 主要入口：`ModuleDesc`（纯数据描述）、`IopModule`（对象安全 trait，管线按它持混合模块）、`par_map_rows`（rayon 按行并行，与串行逐位相同）。
- 单独跑测试：`cargo test -p lightamer-iop-traits`。
