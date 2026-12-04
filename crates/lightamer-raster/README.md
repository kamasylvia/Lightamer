# lightamer-raster

管线共用的浮点像素缓冲：`Frame`（缓冲加区域加格式），工作格式 float32 RGBA 预乘。

- 层：L0（见 `crates/README.md` 总表 `lightamer-raster` 一行；依赖方向由 `cargo xtask layers` 强制）。
- 主要入口：`Frame`、`PixelFormat`、`RasterError`（u64 尺寸核算，溢出是错不回绕）。
- `gaussian`：Deriche IIR 递归高斯（`GaussianBlur`，通用 1-4 通道 `blur` / 4 通道 `blur_4c` / 就地 `blur_in_place`；对照 `tests/gaussian_oracle.rs` 逐位门）。
- `interpolation::interpolate_bilinear`：`fast_guided_filter.h` 双线性（对照 `tests/bilinear_oracle.rs` 逐位门；与 `resample` 族无关）。
- `histogram`：RAW 单通道 u16 直方图（`histogram_raw`，65536 桶逐桶对照 `histogram.c` 的 RAW 臂；去闪烁首用，`levels`/`rgbcurve` 复用）。
- 单独跑测试：`cargo test -p lightamer-raster`。
