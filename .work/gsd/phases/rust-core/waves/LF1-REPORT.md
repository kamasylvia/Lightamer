# LF1：`lightamer-lensfun` 串行化 lensfun 进程级状态（#44）

## 1 摘要

提交清单：

- `b1ce8be2` `fix(lensfun): serialize lensfun's process-global lens state` —— 主改动，`crates/lightamer-lensfun/src/db.rs`。
- `4a9ef372` `fix(lensfun): cite the full regex table range` —— 评审 finding 1 的注释行号修正（同文件一行）；这次修正本身把范围写错了（18-53 不对），已由 `99a9b68d` 订正。
- `99a9b68d` `fix(lensfun): cite the regex table's real range` —— 把 `FFI_LOCK` 文档里的表范围订正为 `lens.cpp:18-44`（同文件一行）。
- `971d798c` `docs(rust-core): correct the LF1 report's table range` —— 本报告勘误（§5 第 1 条）。
- 评审日志（`.work/gsd/phases/rust-core/waves/LF1B-review.log`）的收尾提交——提交哈希自指不可行，不列。

验证读数（均在最后一次改动之后）：

| 命令 | 读数 |
|---|---|
| `CI=1 cargo test -p lightamer-lensfun --locked` | 库单测 1 通过；`fields` 6 通过；`pins` 4 通过；`probe` 2 通过 / 1 忽略；doc-test 0 —— 合计 13 通过 / 0 失败 / 1 忽略（与基线一致） |
| `CI=1 cargo fmt --all --check` | 通过 |
| `CI=1 cargo clippy -p lightamer-lensfun --all-targets --locked -- -D warnings -D clippy::perf -D clippy::indexing_slicing -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic -D clippy::todo -D clippy::unimplemented` | 通过，零告警 |
| `CI=1 RUSTDOCFLAGS="-D warnings" cargo doc -p lightamer-lensfun --no-deps --locked` | 通过 |
| `CI=1 cargo test -p lightamer-pipeline --test tiling_roi_oracle --locked` | 11 通过 |
| `CI=1 cargo test -p lightamer-cli --test lens_link --locked` | 1 通过 |
| `git diff 27b04145..HEAD --stat` | 仅 `crates/lightamer-lensfun/src/db.rs`，+50 / −22 |
| `git diff 27b04145..HEAD -- Cargo.toml Cargo.lock crates/lightamer-lensfun/Cargo.toml` | 零字节 |

## 2 偏差

- 任务书 §2 称正则表由 `_lf_lens_name_compare`（`lens.cpp:1307`）与 `_lf_lens_parameters_compare`（`lens.cpp:1291`）读取。实测不成立：前者是纯 Unicode 字符串比较（`_lf_strcmp`），后者是三个浮点减法比较，都不碰正则表。正则表实际由 `_lf_parse_lens_name`（`lens.cpp:61-92`）读取，入口是 `lfLens::GuessParameters`（`lens.cpp:246-261`），它被 `lfLens::Check`（`lens.cpp:344-346`，加载时每镜头一次，`database.cpp:587`）和 `lfDatabase::FindLenses(camera, …)`（`database.cpp:1193`）调用。注释按事实写。
- 任务书让核的 `find_cameras_ext`：核对结论与塔台一致，不需要这把锁（依据见 §3）。
- 任务书 §3 表格把 `OwnedLens::copy_of` 的 `lf_lens_new` 与 `lf_lens_copy` 分两行；实现上二者在同一临界区内（一把锁覆盖两调用），把「构造的 `++` 与复制之间不许别人动表」显式化，代码更短。
- 未新增测试，理由见 §4。
- 本机资源线关着，未跑任何重门（照任务书）。

## 3 设计

**锁**：原来的 `MLSTR_LOCK` 升级为一把进程级 `static FFI_LOCK: Mutex<()>`，统一经 `fn lock_ffi() -> MutexGuard<'static, ()>` 获取（中毒时沿用既有 `PoisonError::into_inner` 策略：一次 FFI 调用要么完成要么在锁下中止，后来的调用不应级联 panic）。

**覆盖的调用点与依据**：

1. `load_dir` → `lf_db_load_directory`：解析器每个 `<lens>` 先 `new lfLens`（`database.cpp:251`）、再 `lfLens::Check()` → `GuessParameters`（`database.cpp:587`）→ 正则表 + `LC_NUMERIC` 往返；重复条目在 `AddLens` 去重时被析构（`database.cpp:1340-1343`）。
2. `load_bytes` → `lf_db_load_data`：同一解析器。
3. `find_lenses_ext` → `lf_db_find_lenses_hd`：上游在栈上造临时 `lfLens`（`database.cpp:1187`，构造 `++`、返回前析构 `--`），调 `lens.GuessParameters()`（`database.cpp:1193`）。制造者比较 `_lf_mlstrcmp`（`auxfun.cpp:408-439`）只逐语言段做字符串比较，不调 `lf_mlstr_get`，所以这条路径不碰语言缓存。
4. `Drop for LensfunDb` → `lf_db_destroy`：析构整库镜头（`database.cpp:34-47`，大量 `--`）。
5. `OwnedLens::copy_of` → `lf_lens_new` + `lf_lens_copy`：默认构造 `++`（`lens.cpp:108-117`）。
6. `Drop for OwnedLens` → `lf_lens_destroy`：析构 `--`，计数归零时释放正则表（`lens.cpp:119-132`）。
7. `mlstr_field` → `lf_mlstr_get`：`_lf_get_lang` 的函数级 `static` 缓存（`auxfun.cpp:14-49`）。

**不包的调用点与依据**：

- `find_cameras_ext` → `lf_db_find_cameras_ext`：`FindCamerasExt`（`database.cpp:1140-1171`）只造 `lfCamera`（无进程级计数），比较用 `lfFuzzyStrCmp`；其 `Compare(const lfMLstr)`（`auxfun.cpp:619-645`）逐语言段直接比较，不调 `lf_mlstr_get`；`lfCamera::Check`（`camera.cpp:69-75`）纯字段检查。无正则表、无 `setlocale`、无语言缓存。
- `lf_db_new`：只分配空 `lfDatabase`（`database.cpp:21-32`），不造镜头。
- `lf_lens_remove_calib_tca` / `lf_lens_add_calib_tca`：只改校准数组，不碰计数与正则表。
- `lf_free`（`drain_find_results`）：只释放结果数组；条目仍归库所有。
- modifier 族（`modifier.rs:176` `lf_modifier_new`、`modifier.rs:503` `lf_modifier_destroy`）：构造只读 `CropFactor`/`AspectRatio` 等字段（`modifier.cpp:203-253`），析构只释放回调表（`modifier.cpp:270-275`），C 入口在 `modifier.cpp:302-311`；不造 `lfLens`、不读正则表。`Initialize` 也不调 `GuessParameters`/`Check`——全库 `GuessParameters` 调用点只有 `database.cpp:1193`、`lens.cpp:346`（`Check`）与 `lens.cpp:1494`（`lf_lens_guess_parameters` 包装，未绑定）三处。

**锁序与重入**：唯一允许的嵌套是 `FFI_LOCK` → `inner`，出现在 `load_dir`、`load_bytes`、`find_lenses_ext` 三处（进程锁先取）。`Drop for LensfunDb` 在 `FFI_LOCK` 下用 `get_mut`（`&mut self`，不阻塞）。`copy_of`、`OwnedLens::drop`、`mlstr_field` 只取 `FFI_LOCK`；`find_cameras` 只取 `inner`。全 crate 没有「先 `inner` 再 `FFI_LOCK`」的路径；持 `FFI_LOCK` 期间只调用 FFI，不再进入任何会取该锁的 Rust 函数，无重入。所有守卫都是函数内局部变量，不逃逸；`find_lenses_ext` 返回的句柄读取走 `mlstr_field`/`cstr_field`，与本锁不交叉。

**与 `MLSTR_LOCK` 的关系**：合并成一把。两者保护的都是 lensfun 的进程级可变状态（正则表/计数、`LC_NUMERIC` 往返、`_lf_get_lang` 的 `static` 语言缓存，后者还会读 `LC_MESSAGES`），且两条路径从不同时持锁——合并后规则只有一条：凡动进程级状态的 FFI 调用都串行，不必再论证两把锁的交叉。代价是读库加载期间 `Lens::model()` 会等待，产品面只在启动时加载一次（`lightamer-iop-geom` 的进程级 `LazyLock`），可忽略。

**公开 API**：零变化（无任何 `pub` 类型、签名、错误变体改动）。

## 4 测试与反向对照

- 读数见 §1；`tests/fields.rs` 四条各开各库的测试保持并行，未加 `--test-threads=1`，它们就是回归探针。
- 未新增测试：本机是 macOS，竞态不露头（塔台实测 130 次零失败），锁的行为无法在不往产品代码加钩子的前提下被测试区分（任务书禁止加钩子）。既有 `fields` 四条并行就是探针。
- 反向对照：去掉 `load_dir` 上的 `lock_ffi()` 后连跑 3 次 `CI=1 cargo test -p lightamer-lensfun --locked --test fields`，3/3 通过（每次 6 passed）。**本机不红**，与预期一致。真正的门在 Linux 容器：重建后的二进制，四条开库测试 4 线程跑 100 次零失败；再去锁确认崩溃回来。对照实验后已逐字节还原（`git status --porcelain --untracked-files=no` 为空）。

## 5 评审

评审实例（只读，独立 `omp -p`）结论头：**PASS / 0 error + 3 minor**。日志 = `.work/gsd/phases/rust-core/waves/LF1-review.log`（首行即结论头，findings 3 条，全部 minor）。

逐条处置：

1. **minor — `db.rs` 的 `FFI_LOCK` 文档把正则表写成 “table at 18-24”**：偏差属实——18-24 只到 `lens_name_regex[]` 的声明（24 行是 `} lens_name_regex [] =`），表项在 26-43，整个数组占 `libs/lensfun/lens.cpp:18-44`；评审给的替换值 18-53 不成立（越过数组落进 `_lf_parse_float` 的 46-59），`4a9ef372` 按它改也是错的。`};` 在 44 行，45 行空行，46 行起是 `_lf_parse_float`；评审日志第 63 行与第 97 行是评审实例的原话，保留不改；实际订正 = 提交 `99a9b68d`（`db.rs` 一行注释，18-53 → 18-44）。
2. **minor — 本报告 §3 原写「制造者比较走 `_lf_mlstrcmp` → `lf_mlstr_get`」**：属实不成立；`_lf_mlstrcmp`（`auxfun.cpp:408-439`）不调 `lf_mlstr_get`，find_lenses 不碰语言缓存。已删掉该因果（本报告 §3 第 3 条），合并锁的正当理由改为「同一类进程级状态 + 两路径从不同时持锁」（§3 末段）。代码注释本来只把语言缓存挂在 `lf_mlstr_get` 上，无需改。
3. **minor — 本报告两处行号精度**：modifier 构造函数体到 `modifier.cpp:253`（非 232），`GuessParameters` 的 C 包装调用在 `lens.cpp:1494`（1492 是签名行）。已在 §3 改正。

评审自己复跑的命令读数与 §1 一致（crate 13 通过 / 0 失败 / 1 忽略；fmt、clippy、rustdoc 全绿；下游 11 + 1 通过）。无 error 级 finding。

## 6 技能偏差

- `ohmyrust`：只跑只读 `audit`（经分发器，`--cwd crates/lightamer-lensfun --json`），读数 35 error / 8 warning、score 0——全是既有约定不匹配（它只认紧邻 `unsafe` 上两行的 `SAFETY:`，本仓用多行 `// SAFETY: …`；`build.rs`/测试里的 `unwrap` 等），本次改动的行没有新增 finding。`gate`/`init`/`doctor`/`clean` 按任务书与仓库边界不跑。
- `rust-best-practices` 建议 `thiserror` 做库错误、一测一断言：本仓手写错误类型、不跟一测一断言，按本仓。
- 技能建议用 `#[expect(clippy::…)]` 带 `reason`：本仓未新增任何 lint 抑制，无需适用。

## 7 遗留

- Linux 容器门（4 线程 × 100 次零失败，再去锁复现崩溃）由塔台执行；本机无法复现该竞态。
- 未新增测试的取舍见 §4；若日后想在 CI 里钉住，可在 Linux 容器侧把 `fields` 的并行复跑作为门，不必改产品代码。
