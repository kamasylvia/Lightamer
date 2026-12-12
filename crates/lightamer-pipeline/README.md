# lightamer-pipeline

管线内核：链提交、几何前后推、格式协商、分块决策、执行与行带流式。

- 层：L2（见 `crates/README.md` 总表 `lightamer-pipeline` 一行；依赖方向由 `cargo xtask layers` 强制）。
- 主要入口：`chain`（提交与几何；B14-0 起 `PipeNode`/`CommittedNode` 带 `blend`，`build_chain` 按输入空间门控并拒 RAW/JzCzhz/无空间）、`tiling`（整片/分块：`decide` ptp、`decide_roi` roi 变体含拟合与 Nelder-Mead）、`render`（渲染执行；roi 分块走紧致逐块视图；B14-0 起节点处理后整面一次均匀混合，B14-2a 起按 `BlendSettings.mode` 选行函数、缓存键折入模式（缺省 normal2 不折））、`stream`（行带流式 `render_stream`；B8-2 起 `WholeImage` 节点先经 `prepare_full_stats` 整幅预处理再流式，只 `Proxy` 仍拒绝；带均匀混合的节点逐片就地混——条带与分块都与整幅逐位相同；带蒙版的节点仍 typed 拒收）。`TILING_FULL_ROI` 派发与默认 overlap 4 在 B8-4b 落地（对照架 `tiling_tu.c` + `lens_tu.cpp` 入口）。
- 单独跑测试：`cargo test -p lightamer-pipeline`。
