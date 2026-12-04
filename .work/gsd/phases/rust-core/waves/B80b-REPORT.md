# B8-0b 执行报告：lensfun 座位补遗（默认旗标 + 字段镜像 + 数据口径）

lane：B8-0b（执行代理直做）· 日期：2026-12-04 · 基线 `0217b5f1d5`（只读 `refs/dt-master`，未碰 darktable/darktamer 工作树）
HEAD 基线：`9808d6f4`（派发前核对一致）· 时间盒 ≤1.5h 墙钟 · 单提交

## 1. 结论头

- 浮点旗标改编译器默认（删 `-ffp-contract=off -fno-fast-math`），`flags.make` 亲核无浮点旗标；全矩阵探针四面 0 差（几何 3×8704、TCA 3×26112、暗角 3×65536 字节、匹配 8 组、鱼眼 8×8），几何包络断言已删改逐位。
- `lfMount`/`lfCamera`/`lfLens` 按头文件 `#[repr(C)]` 只读镜像（`lfDatabase`/`lfModifier` 仍不透明；校准数组只占位不读内容；零写方法）；`Camera`/`Lens` 取值方法集合按 `lens.cc` 非 GUI 路径实读登记（§2）；字符串经 `lf_mlstr_get`（与 `lens.cc` 同一调用）；`lf_mlstr_get` 的静态语言缓存由进程级 `Mutex` 串行化（§3）。
- 两道常跑守卫：表头顺序守卫（头文件成员序列逐一相等 + `size_of` 16/40/120 + 全字段偏移）与已知值数据测试（值先打印后钉，见 §3）。
- `.gitmodules` 分支名改 `release_0.3.x`（钉点确在该分支、已分叉的 `master` 上不在）+ 两条断言；新增常跑前置检查 `homebrew_baked_database_matches_pin`（本机 Homebrew 自带数据与钉子哈希全等，绿）。
- 文档：README 三处、`NOTICE` 旗标半句、`LICENSE-AUDIT.md` §29 补遗小节（append-only，10+/0-）、`ORACLE-BASELINE.md` §8。
- 零新增 Cargo 依赖（`Cargo.lock` 无 diff）、零手写 C/C++（无新增 `.c/.cpp/.h`）、禁动项零触碰（见验收清单）。

## 2. 字段登记表（`lens.cc @ 0217b5f1d5` 非 GUI 路径直读，函数:行 → 成员）

读数方法：`git -C refs/dt-master show 0217b5f1d5:src/iop/lens.cc` 全文 grep `->Maker/Model/Variant/Mount/Mounts/CropFactor/Type/MinFocal/MaxFocal/MinAperture/MaxAperture/CenterX/CenterY/AspectRatio/Score/Name/Compat/Calib` + `lf_mlstr_get`，按函数边界归因；GUI 起点 `/* Lensfun GUI start */`（:3971，首函数 `_precision`:3979；:3952-3970 为 `cleanup_global`）之后的不计。

| 函数:行 | 成员 | 用法 |
|---|---|---|
| `_get_modifier`:1032 | `lfLens.Type` | 与 `target_geom` 比对 |
| `_process_lf`:1407 | `lfLens.Maker` | 非空检查（镜头是否装定） |
| `_process_cl_lf`:1690 | `lfLens.Maker` | 同上 |
| `_distort_transform_lf`:1854 | `lfLens.Maker` | 同上 |
| `_distort_backtransform_lf`:1896 | `lfLens.Maker` | 同上 |
| `_distort_mask_lf`:1939 | `lfLens.Maker` | 同上 |
| `_modify_roi_in_lf`:2021 | `lfLens.Maker` | 同上 |
| `_commit_params_lf`:2146 | `lfCamera.CropFactor` | 定 `d->crop` |
| `_commit_params_lf`:2183-2184 | `lfLens.CalibTCA` | 手动 TCA 覆盖前判空并逐个移除（后接 `RemoveCalibTCA`/`AddCalibTCA` 方法调用，操作的是 `*d->lens = *lens[0]` 拷贝） |
| `_commit_params_lf`:2209 | `lfLens.Type` | `do_nan_checks` 短路判定 |
| `reload_defaults`:3867 | `lfCamera.Mount[0]` | `islower` 定焦镜头机身判定 |
| `reload_defaults`:3892 | `lfCamera.Mount[0]` | 同上 |
| `reload_defaults`:3901/3903 | `lfLens.Model` | `strlen` 取最短（读默认串字节前缀，非 `lf_mlstr_get`） |
| `reload_defaults`:3909 | `lfLens.Model` | `dt_strlcpy_to_fixed` 字节拷贝进 `d->lens` |
| `reload_defaults`:3912 | `lfLens.Type` | 默认 `target_geom` |
| `reload_defaults`:3916 | `lfCamera.CropFactor` | 定 `d->crop` |

去重后非 GUI 直读成员：`lfLens.{Maker, Model, Type, CalibTCA}` + `lfCamera.{Mount, CropFactor}`。其余（`Min/MaxFocal`、`Min/MaxAperture`、`Mounts`、`Variant`、`AspectRatio`、`CenterX/Y`、`Score`、`Name`、`Compat`）只在 GUI 段（:4092 起 `_camera_set`/`_lens_set`/菜单构造）出现。非 GUI 段零 `lf_mlstr_get` 调用（9 处调用全在 GUI 段 :4131-4593）。

## 3. 镜像与两道守卫

- 镜像（`src/ffi.rs`）：三结构体 `#[repr(C)]`，字段名/顺序/类型逐字对头文件（`lfMLstr` = `*mut c_char`；`Type` = `c_uint`，与既有 `LF_*` 常量同族——C enum 恒 4 字节，布局等价；校准数组 = `*const c_void` 占位）。三结构体无虚函数、无基类（`awk` 亲核 `virtual` 零命中），`#ifdef __cplusplus` 段只有成员函数，故布局即 C 结构体。`lfDatabase`/`lfModifier` 保持不透明枚举。
- `lf_mlstr_get` 声明：`fn(*mut c_char) -> *const c_char`——C 原型 `const char *lf_mlstr_get(const lfMLstr str)` 的 `const lfMLstr` = `char *const`（指针 const、内容非 const），忠实转写即此。NULL 进 → NULL 出（`auxfun.cpp:57-60` 亲核），否则返回条目内借用指针（调用方永不释放）。
- 取值方法（`src/db.rs`，全部 `#[must_use]` + `///`）：`Camera::{maker, model, mount, crop_factor}`，`Lens::{maker, model, lens_type, min_focal, min_aperture, has_tca_calibration}`。字符串三 None 条件（字段 NULL / 取值 NULL / 非 UTF-8）文档写明；`lens_type` 经 `Geometry::from_raw`（`modifier.rs` 新增 `pub(crate)`，超族 → `Unknown`）；`has_tca_calibration` 只判 `CalibTCA` 空否，内容不读。无写方法。
- `unsafe` 仍限本 crate：取值每块带 SAFETY（存活论证 = 句柄借数据库 + 装载/析构取 `&mut` 禁别名 + 镜像由守卫钉死 + 条目借用期不可变）。字符串生命周期 `Option<&'db str>` 绑数据库。
- `MLSTR_LOCK`（静态 `Mutex<()>`，只盖 `lf_mlstr_get` 调用本身）：`_lf_get_lang`（`auxfun.cpp:14`）用函数两处 `static`（`lang[16]` 缓冲 + 从未被赋值的 `last_locale`，:21-28），共享句柄并发调取值会竞写该缓冲区；锁只盖调用（返回指针指向条目内，不指向静态区）。同库装载与取值不可能并发（装载取 `&mut`）；跨库并发（甲库装载 ∥ 乙库取值）须外部串行化（与既有跨库装载约定同——`setlocale` 进程全局、与类别无关，自审 M2）。
- 表头顺序守卫（`tests/fields.rs::header_member_order_matches_mirror`，常跑）：解析 `lensfun.h.in` 三结构体 `#ifdef __cplusplus` 前的公开成员声明序列（类型 + 名字），与 Rust 侧期望序列逐一相等；`size_of` 16/40/120（推导注释在测试内：`lfLens` 含 `Type` 后 4 字节对齐垫 + 尾部 4 字节垫）；另加全字段 `offset_of!` 断言（Rust 侧锚：期望序列 ↔ 实际布局）。
- 已知值测试（`tests/fields.rs::known_entry_values`，常跑；期望值打印原文见 §8）：`SONY/ILCE-7RM5 → model "Alpha 7R V"、mount "Sony E"、crop 1.0`；`Nikon/Nikon Z 8 → model "Z 8"、mount "Nikon Z"、crop 1.0`；鱼眼 `lens_type FisheyeEquisolid、min_focal 8.0`；RF50 `lens_type Rectilinear、min_aperture 1.8`。显示串与 EXIF 检索串可不同（如 `ILCE-7RM5` → `Alpha 7R V`），测试注释写明。
- `src/lib.rs` 头注已改如实表述。

## 4. 旗标与逐位数值

- `build.rs`：删两条 `cxxflag`；头注改写（默认口径理由 + FMA 代价明示）。`flags.make` 亲核：`CXX_FLAGS = -ffunction-sections … -O3 -DNDEBUG -std=c++11 -arch arm64 …`，无浮点旗标。
- `tests/probe.rs`：`assert_geom_bound` 及其包络注释删除；小门/全矩阵/鱼眼三处改逐位断言（差数 == 0）。
- 重编后全矩阵输出（`cargo test -p lightamer-lensfun -- --ignored`，见 §8 命令）：
  - config0/1/2：`armed 0xb/0xb`，几何 `0/8704 max_abs=0 max_rel=0 max_ulp=0`，TCA `0/26112` 全零，暗角 `0/65536` 字节。
  - 匹配计数 8 组全等：243/38/74/119/0 + 5/22/0。
  - 鱼眼 8×8：0/128（小门内断言，随常跑）。
- `apply_color` 文档：`x`/`y` 句改如实表述（`mod-color.cpp:123-141` 亲核：`pixels` 块起点逐行 `+ row_stride`，`x`/`y` 只进半径计算；偏移不影响写入范围，只影响暗角中心）。逻辑零改。

## 5. `.gitmodules` 与对照数据前置检查

- `.gitmodules`：lensfun `branch = master` → `release_0.3.x`。证据：`merge-base --is-ancestor 101c745e origin/release_0.3.x` 成功（该分支含钉点后还有 `ebfbe426` 等提交），`origin/master` 上不在（`MASTER-NO`）。
- `submodule_pin_matches` += 两条断言（分支名 == `release_0.3.x`；钉点是该分支祖先）。
- `homebrew_baked_database_matches_pin`（常跑）：目录存在时文件名集合 + 逐文件 sha256 等于 `DB_MANIFEST`，失败信息写明后果（回落链 + 门不可信 + 重估钉点）；不存在打印 SKIP。实现上把两测试的清单比对抽成 `assert_db_dir_matches_manifest` 共用。本机实测绿（Homebrew 自带数据与钉子全等）。
- `docs/ORACLE-BASELINE.md` §8：可执行表述（`XDG_DATA_HOME=<空临时目录>` + 前置检查测试名 + 官方包不受影响）。

## 6. 文档改动清单

- `crates/lightamer-lensfun/README.md`：旗标/字段镜像/对照数据口径三处更新（+ 钉点分支名）。
- `NOTICE`：lensfun 条目构建旗标半句 → `compiler-default floating-point flags`；其余一字不动（diff 2+/2- 即该句）。
- `docs/LICENSE-AUDIT.md`：§29 末尾追加「补遗（B8-0b，2026-12-04）」①②③④（10+/0-，append-only 亲核：`grep -c "^-[^-]"` = 0）。
- `docs/ORACLE-BASELINE.md`：末尾追加 §8（7+/0-）。

## 7. 全套校验命令与结果

- `Scripts/machine-guard.sh` → `GUARD PASS (heavy=0 free=69% …)`（重活前；各轮均过）
- `cargo build --workspace --all-targets` → 0 警告，`Finished in 41.69s`
- `Scripts/rust-test.sh` → fmt OK + clippy（`-D warnings -D clippy::perf`）OK；`tests total passed=1145`（基线 1142 + 本批 3：`fields` 2 + `homebrew_baked_database_matches_pin` 1；failed 0 / ignored 20 沿脚本口径）
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` → 0 警告（1m40s，31 crate）
- `cargo xtask layers` → `OK: 31 crates, no layering violations`；`check-order-sync --upstream refs/dt-master` → `OK (97 modules …)`；`check-no-iop-names` → `OK (97 names, 4 roots clean)`；`cargo deny check` → `advisories ok, bans ok, licenses ok, sources ok`
- `cargo test -p lightamer-lensfun` → lib 1 + fields 2 + pins 4 + probe 2，全绿，1 ignored；`-- --ignored` 全矩阵见 §4（四面 0 差，0.51s）
- 15 模块 `extract.sh <mod> --check` → 15/15 OK；`--pincheck` → `PINCHECK OK: all dt fragments at 0217b5f1d5`
- `Scripts/rust-budget.sh` → overall PASS（两计时门 advisory：swap 5760MB；`target/` 15861MB ≤ 20GB，无需清理；rc=0）
- `Cargo.lock`：`git status` 无改动，包计数 861（= B8-0 的 830 + 31）；新增 `.c/.cpp/.h`：零（`git status` 亲核）；禁动文件：零触碰（§1 名单 grep 亲核）
- 已知值打印原文（钉值前）：`camera SONY/ILCE-7RM5: maker=Some("Sony") model=Some("Alpha 7R V") mount=Some("Sony E") crop=1.0`；`camera Nikon/Nikon Z 8: maker=Some("Nikon") model=Some("Z 8") mount=Some("Nikon Z") crop=1.0`；`fisheye: … type=FisheyeEquisolid min_focal=8.0 min_aperture=4.0 tca=true`；`prime: … type=Rectilinear min_focal=50.0 min_aperture=1.8 tca=true`
1. D1（§1-3）：任务书称非 GUI 段约 :3696–3952——实读 `lens.cc` 非 GUI 路径遍及全文件（`_get_modifier`:1032 起诸像素腿），:3696–3952 只是 `init_global`/`reload_defaults`/`cleanup_global` 三函数。登记表按实际函数边界归因（§2），不受此影响。
2. D2（§1-3）：任务书称 `lens.cc` 经 `lf_mlstr_get` 取显示串——实读 9 处调用全在 GUI 段；非 GUI 路径对 `Model` 是**裸字节读**（`strlen`/`strlcpy`，`reload_defaults`:3901/3909）。本批取值仍按任务书走 `lf_mlstr_get`（GUI 同调用）；差异的语义影响（locale 非默认时默认串 vs 当前语言串）留给 B8-4 评估，已记挂账 M2。
3. D3（§1-2 行号）：`lfMLstr` :110、`lf_mlstr_get` :154、`lfMount` :203、`lfCamera` :320、`lfLens` :801——与任务书逐条相符，无偏差。
4. D4（§3-3 尺寸）：`lfCamera` 40 / `lfLens` 120 / `lfMount` 16——与任务书相符（`lfLens` 120 含两处 4 字节垫，推导见测试注释）。
5. D5（§1-4）：`apply_color` 的 `x`/`y` 偏移不是缺陷——`mod-color.cpp:123-141` 亲核属实，逻辑零改，只改文档句 + SAFETY 收窄（原 SAFETY 的「零偏置情形」限定词同样失实，一并改）。
6. D6（§4-2 测试位置）：任务书说 `tests/pins.rs` 新增测试——照做；清单比对逻辑与既有测试抽共用 helper（`assert_db_dir_matches_manifest`），属卫生重构，既有测试行为不变。
7. D7（clippy 三绊）：`used_underscore_binding`（`drop(_guard)` → 块作用域 `_locked`）、`needless_option_as_deref`（`Option<&str>` 上多余）、`similar_names`（`start`/`stars` → `ptr_depth`）。另 `cargo fmt` 一处（鱼眼断言换行）。修后重跑，见 §7。
8. D8（执行勘误）：`similar_names` 修复时一批次 range 误吞 `fields.rs` 的 trim/skip 三行，致全套轮 `header_member_order_matches_mirror` 红一次；补回后单测 + 全套重跑全绿。最终文件以 §7 轮为准。

## 9. 挂账

- M1（B8-4）：`reload_defaults` 的裸字节 `Model` 读 vs `lf_mlstr_get` 当前语言串——locale 非默认时的语义差，转写 `reload_defaults`（默认镜头选择）时评估。
- M2（B8-3）：`XDG_DATA_HOME` 隔离规则落地 + 行为验证（本批只落前置检查与文档）。
- M3（B16）：沿用 B8-0 M1（数据库嵌入 vs 目录分发 + 随包文本 + 版权屏）。
- M4（复评）：沿用 B8-0 M4（`lensfun` 0.7.0 纯 Rust 候选，B8 收口后复评）。
- M5（用户过目）：沿用 B8-0 验收未勾项（§29 结论 + M2/M3 决策；P4 追认塔台已给，见 §29 补遗④）。

## 10. 风险

- R1（关）：默认旗标后几何面若非 0 差则停手——实测 0 差，未触发。
- R2：`_lf_get_lang` 静态缓存由 `MLSTR_LOCK` 串行化；若上游另有静态可变状态被取值路径触及，锁同样覆盖（取值只调 `lf_mlstr_get` + 只读字段）。跨库装载 ∥ 取值须外部串行化（M2 处置：约定已写入 `MLSTR_LOCK` 文档）。
- R3：`Type` 用 `c_uint` 镜像 C enum——LP64/macOS 上 C/C++ enum 恒 4 字节，`size_of`/`offset_of` 双钉；跨平台若 enum 宽度变，守卫即红。
- R4：数值随编译器版本 FMA 选择而变——任务书裁定的已知代价，无可复现构建承诺；Homebrew 升编译器后探针即见分晓（逐位门）。

## 11. 自审处置（`B80b-review.log`：PASS / 0 error + 4 minor → 4/4 已处置）

复审日志原文未改，处置逐条如下：

- M1（GUI 起点行号，属实）：报告 §2 `:3955` → `:3971`（`grep` 复核：`cleanup_global`:3952-3970，注释在 :3971；首函数 `_precision`:3979 不变）。分类结论不受影响。
- M2（跨库装载 ∥ 取值 `setlocale`，属实）：`db.rs` 的 `MLSTR_LOCK` 文档补跨库串行化约定（`setlocale` 进程全局、与类别无关）；报告 §3 同句 + R2 同步改。代码行为零改（纯注释）。
- M3（`last_locale` 从未赋值，属实）：`grep` 复核全文件仅 :22 初始化 + :28 只读；报告 §3 句补「两处 static」半句。
- M4（§12 清单勾选，属实）：§7 即后台轮结果，勾选。

处置后复核（M2 触及 `db.rs` 注释）：`cargo check -p lightamer-lensfun` + `cargo test -p lightamer-lensfun --test fields` + `RUSTDOCFLAGS="-D warnings" cargo doc -p lightamer-lensfun --no-deps` 全绿（注释改动，至少覆盖编译/文档/受影响测试）。

## 12. 验收清单

- [x] 默认旗标重编 + `flags.make` 亲核 + 全矩阵四面 0 差 + 包络断言删除
- [x] 字段镜像（顺序/类型逐字）+ 取值集合按登记表 + 两道常跑守卫绿
- [x] `.gitmodules` 分支名 + 两条断言 + 前置检查绿
- [x] 文档四处（README/NOTICE/§29 补遗 append-only/§8）
- [x] `Cargo.lock` 无 diff + 零新增 `.c/.cpp/.h`（命令见 §7）
- [x] 全套校验（§7：build 0 警告 / 1145 / doc / layers / pincheck / budget PASS）
- [x] 自审（§11：PASS / 0 error + 4 minor → 4/4 已处置，日志原文入库）
- [x] 单提交（`refs #32`，不 push）
