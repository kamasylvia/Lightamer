# lightamer-color

色彩管理：lcms2 薄封装加矩阵数学（B3-2a 首填）。

- 层：L1（见 `crates/README.md` 总表 `lightamer-color` 一行；依赖方向由 `cargo xtask layers` 强制）。
- 主要入口：`white_point_from_temp`（工作区唯一的 lcms2 调用：日光色温的 CIE xy 白点，色温模块用）。
- 单独跑测试：`cargo test -p lightamer-color`。
- 共享曲线求值器与色度范数（B11-0）：`curve::{Curve, SplineType, CurveError}`（`curve_tools.c` + `draw.h` 求值链逐行转写，盒恒 `[0,1]`）、`profile::{RgbNorm, rgb_norm, matrix_luminance, camera_luminance, uncompensate_middle_grey}`（`rgb_norms.h` + `iop_profile.h` 相关段）。B11-1 补：`profile::compensate_middle_grey`（正向补偿，只对照架门在用）与 `estimate_exp` 改公开。
