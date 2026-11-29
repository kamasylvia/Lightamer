# lightamer-decode

解码：rawspeed 相机 RAW（B2-a）加纯 Rust 栅格解码 JPEG/PNG/TIFF（B2-b）。

- 层：L1（见 `crates/README.md` 总表 `lightamer-decode` 一行；依赖方向由 `cargo xtask layers` 强制）。
- 主要入口：`DecodeError`（类型化错误）、`read_exif`（EXIF 光学参数）、`image::RawMetadata` / `image::Mosaic`（解码元数据与裁剪后马赛克面）。
- 单独跑测试：`cargo test -p lightamer-decode`。
