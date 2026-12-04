# lightamer-lensfun

lensfun 0.3.4 的库座位：静态库构建（`build.rs` 走 lensfun 自带 CMake，只建库本体）加 C API 安全封装（B8-0 首填，B8-0b 补遗）。

- 层：L1（外部库封装，与 `lightamer-decode` 同层；依赖方向由 `cargo xtask layers` 强制）。
- 钉点：代码 `external/lensfun` 子模块 `v0.3.4`（提交 `101c745e`，见 `docs/LICENSE-AUDIT.md` §29；`.gitmodules` 分支名 `release_0.3.x`，钉点确在该分支上）；数据 = 同提交自带的 `data/db/`（56 文件）。
- 构建旗标：编译器默认（与 Homebrew 配方、rawspeed 座位同口径；B8-0 的严格旗标已撤）。自建库与 Homebrew dylib 四面逐位相同（几何/TCA/暗角/匹配，见 `docs/LICENSE-AUDIT.md` §29 补遗）。代价：数值可能随编译器版本的乘加融合选择而变；本仓库不做可复现构建。
- 字段镜像：`lfMount`/`lfCamera`/`lfLens` 按头文件公开成员 `#[repr(C)]` 只读镜像（`lfDatabase`/`lfModifier` 仍不透明）；`Camera`/`Lens` 只读取值方法（机身 maker/model/mount/crop_factor，镜头 maker/model/lens_type/min_focal/min_aperture/has_tca_calibration）；表头顺序守卫 + 已知值测试见 `tests/fields.rs`。
- 对照数据口径：钉子不变（代码 `101c745e` + 其自带 `data/db`）；基线对照二进制默认读用户更新目录快照（比钉子新），故凡启动含 `lens` 的基线对照必须设 `XDG_DATA_HOME=<空临时目录>`（规则由 B8-3 落地；前置检查 = `tests/pins.rs::homebrew_baked_database_matches_pin`，比 Homebrew 自带数据与钉子的哈希）。
- 主要入口：`LensfunDb`（装载 + 相机/镜头查找，`Send + Sync`）与 `Modifier`（`Send`，每线程一个）。
- 本 crate 是工作区里除 `lightamer-decode`、`lightamer-oracle` 外唯一含 `unsafe` 的 crate（FFI 边界，见 `src/lib.rs` 头注）。
- 数据库嵌入二进制（约 4.2 MB）留到分发波（B16）；目前测试从子模块目录装载。
- 单独跑测试：`cargo test -p lightamer-lensfun`（完整 A/B 探针是 `#[ignore]`，见 `tests/probe.rs`）。
- B8-4a 增补（`lens` 模块转写）：`ffi` 加镜头生命周期（`lf_lens_new/destroy/copy`）与 TCA 标定池（`lf_lens_add/remove_calib_tca`）+ `lfLensCalibTCA` 镜像（`Model: c_int`/`Focal`/`Terms[6]`）与 `LF_TCA_MODEL_*` 三常量；`db` 加 `OwnedLens`（深拷贝 RAII：`copy_of/clear_tca/add_linear_tca`，`Send+Sync`）与显式 `sflags` 查找（`find_cameras_ext/find_lenses_ext`，旧 `find_*` 委托 `LOOSE`）；`modifier` 加 `new_for_owned/initialize_for_owned` 桥与 `Sync`（契约：并发仅四 const apply 腿，上游 OpenMP 共享为据）。守卫：`tests/fields.rs`（TCA 镜像表头顺序 + `sflags=0` 命中 + 拷贝/TCA 行为回环）。
