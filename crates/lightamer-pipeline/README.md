# lightamer-pipeline

管线内核：链提交、几何前后推、格式协商、分块决策、执行与行带流式。

- 层：L2（见 `crates/README.md` 总表 `lightamer-pipeline` 一行；依赖方向由 `cargo xtask layers` 强制）。
- 主要入口：`chain`（提交与几何）、`tiling`（整片/分块）、`render`（渲染执行）、`stream`（行带流式 `render_stream`；B8-2 起 `WholeImage` 节点先经 `prepare_full_stats` 整幅预处理再流式，只 `Proxy` 仍拒绝）。
- 单独跑测试：`cargo test -p lightamer-pipeline`。
