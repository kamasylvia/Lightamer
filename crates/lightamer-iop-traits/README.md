# lightamer-iop-traits

模块契约与共用词表：描述、模块 trait、错误、像素视图、按行并行。

- 层：L0（见 `crates/README.md` 总表 `lightamer-iop-traits` 一行；依赖方向由 `cargo xtask layers` 强制）。
- 主要入口：`ModuleDesc`（纯数据描述）、`IopModule`（对象安全 trait，管线按它持混合模块；B8-1 加 `image_defaults` 按图默认值钩子，默认空表 + 不启用；B8-2 加 `prepare_full_stats` 链输入整幅统计钩子，默认空实现）、`par_map_rows`（rayon 按行并行，与串行逐位相同）。B14-2b：`BLEND_CONTROLS` = 节 + 模式下拉框（`BLEND_MODE_KEY`，十二个上游 GUI 标签）+ 不透明度滑杆。
- 图像事实：`ImageInfo`（B8-1 加常在的 `ExifFacts`：机身三串定长数组 + 七个光学/曝光浮点，仍 `Copy`）与 RAW 专有的 `RawFacts`。
- 链状态：`PipeState`（B8-2 加 `sensor_levels` 传感器黑白位发布 + `linear_pass` 线性变换记录发布）。
- 引擎消费（B9-3）：`sort_chain_for` 对设置未点的模块问 `image_defaults`，`true` 即补启用默认实例；`enabled` 保持 `bool`（无意见与默认关同效，旧三态债结）；签名新增 `kind: PipeKind`（问答可按管线种类变，首例 gamma 在 Export 下关）。
- 单独跑测试：`cargo test -p lightamer-iop-traits`。
