# lightamer-geom

管线几何原语：感兴趣区域（`Roi`）。

- 层：L0（见 `crates/README.md` 总表 `lightamer-geom` 一行；依赖方向由 `cargo xtask layers` 强制）。
- 主要入口：`Roi`（x/y/w/h/scale，取整规则移植自 darktable `dt_iop_roi_t`，整数溢出报 `RoiError`）。
- 单独跑测试：`cargo test -p lightamer-geom`。
