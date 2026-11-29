# lightamer-raster

管线共用的浮点像素缓冲：`Frame`（缓冲加区域加格式），工作格式 float32 RGBA 预乘。

- 层：L0（见 `crates/README.md` 总表 `lightamer-raster` 一行；依赖方向由 `cargo xtask layers` 强制）。
- 主要入口：`Frame`、`PixelFormat`、`RasterError`（u64 尺寸核算，溢出是错不回绕）。
- 单独跑测试：`cargo test -p lightamer-raster`。
