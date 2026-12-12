# lightamer-blend

混合模式（B14-0/2a：十二个模式的逐像素运算；栅格化与成形蒙版归 B14-1）。

- 层：L1（见 `crates/README.md` 总表 `lightamer-blend` 一行；依赖方向由 `cargo xtask layers` 强制）。
- 现状：B14-0 已填（`BlendSettings` + 显示 RGB / Lab 两条 normal 原位混合；对照架 `blend` 模块 3 段 + `csrc/blend_tu.c`）。B14-2a 填十二个模式（`BlendMode::ALL`：normal2 / average / difference2 / bounded / lighten / darken / screen / multiply / add / subtract / overlay / softlight；显示 RGB 十一行 + Lab 十一行，逐位对对照架；`BlendSettings.mode` 缺省不落键、缓存键非缺省才折）。B14-1a/1b 的圆 / 渐变 / 椭圆栅格化在 `mask.rs`；B14-1b′-1/2 的 path 几何在 `path.rs`（上游 `_path_get_pts_border` 逐行转写，含自交消除位图扫描与跳过区写回）；B14-1b′-3 的 path ROI 光栅化同文件（上游 `_path_get_mask_roi` + 包围盒 / 裁剪 / 羽化三件，可选 `MaskExtent` 输出）。B14-1c-a 的组折叠同文件：七个算子（maximum 缺省，另有 screen / minimum / product / sum / difference / exclusion）、组输出反转与组不透明度，逐行对应上游 `_group_get_mask_roi_flexi`；产品路径已走 `mask::rasterize`（pipeline `render.rs`）。
- 主要入口：`BlendSettings::checked` / `BlendSettings::with_mode`（0–100 校验 + 模式）/ `blend_{uniform,masked}_{rgb,lab}[_mode]`（四通道 f32 面原位混合；不带 `_mode` 的四个是 normal2 便捷入口）；`mask::rasterize`（成形蒙版）；`path::path_points`（path 轮廓与羽化边界，保留上游数组布局）；`path::path_mask_roi`（path 的 ROI 光栅化，返回 `PathRoiOutcome`）；错误类型手写 `BlendError`。
- 单独跑测试：`cargo test -p lightamer-blend`（含 path 三辅助函数的对照架直门：`path.rs` 底部单测经开发依赖调 oracle 探针；`mask.rs` 底部另有七个折叠算子与组反转/组不透明度的手算门）；path 的逐位门在 `crates/lightamer-pipeline/tests/path_oracle.rs`（几何 + ROI 光栅化，含 extent 与跳过区用例）。
