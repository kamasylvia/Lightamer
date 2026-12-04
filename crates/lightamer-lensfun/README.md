# lightamer-lensfun

lensfun 0.3.4 的库座位：静态库构建（`build.rs` 走 lensfun 自带 CMake，只建库本体）加 C API 安全封装（B8-0 首填）。

- 层：L1（外部库封装，与 `lightamer-decode` 同层；依赖方向由 `cargo xtask layers` 强制）。
- 钉点：代码 `external/lensfun` 子模块 `v0.3.4`（提交 `101c745e`，见 `docs/LICENSE-AUDIT.md` §29）；数据 = 同提交自带的 `data/db/`（56 文件，与对照二进制所链的 Homebrew 库所装数据逐字节相同；对照二进制运行时实际另读用户目录快照，见 §29）。
- 主要入口：`LensfunDb`（装载 + 相机/镜头查找，`Send + Sync`）与 `Modifier`（`Send`，每线程一个）。
- 本 crate 是工作区里除 `lightamer-decode`、`lightamer-oracle` 外唯一含 `unsafe` 的 crate（FFI 边界，见 `src/lib.rs` 头注）。
- 数据库嵌入二进制（约 4.2 MB）留到分发波（B16）；目前测试从子模块目录装载。
- 单独跑测试：`cargo test -p lightamer-lensfun`（完整 A/B 探针是 `#[ignore]`，见 `tests/probe.rs`）。
