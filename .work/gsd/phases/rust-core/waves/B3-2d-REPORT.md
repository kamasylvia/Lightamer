# B3-2d 报告：highlights 补绘 + 白平衡晚校正补齐

lane B3-2d（omp）。HEAD 起点 `b8286d87`（已亲核）。工作树里
`.work/gsd/phases/rust-core/waves/VERIFY.md` 与 `B3-2b-prompt.md` 有塔台未提交的改动，未碰。
上游基线一律 `release-5.7.0`（`Lightamer-rust-spike/refs/dt-master`，只读）。
行号无前缀指 `src/iop/hlreconstruct/inpaint.c`；`highlights.c` 与
`temperature.c` 另注。

## 一、对照架：补绘可跑 + chroma 发布

- 零新片段：`highlights_inpaint.inc`（B3-2b 原样整取）直接跑；chroma 填充复用
  已抽出的 `_find_coeffs` + `_calculate_bogus_daylight_wb`
 （`temperature_coeffs.inc`）。`tools/extract.sh` 与 `upstream/` 零改动，
  `--check` 四模块终值见 §8。
- `temperature_tu.c` 加 `oracle_temperature_publish_chroma`（glue，调文件内
  verbatim 函数）：镜像 `reload_defaults` 的 `:1548-1595` 填充——`daylights`
  初值 ones（`_temp_array_from_params` 读 `dcoeffs=1.0`，`:1521-1522`），bogus
  腿成功覆写四 lane，Daylight 预设搜索落在零 count stub 上；`as_shot` 在矩阵
  支持捕获上是 `_find_coeffs` 绿归一，否则 ones。
- `chain.c`：`dev.chroma` 起手 `dt_dev_init_chroma` ones（`develop.c`）；链里有
  temperature stage 即在 process phase 前发布；`StateOut` 加
  `temp_as_shot[4]`/`temp_d65[4]` 双精度（ABI 92 → 160 字节，`temp_late`
  之后 4 字节对齐填充）。
- `NDEBUG`（`build.rs` verbatim TU）：X-Trans 补绘在均匀对角邻域 legitimate
  地走到 `roff[f0][f0]`（`inpaint.c:27` assert），上游 Release 编译掉 assert
  后以单位比值继续算——对照架跟上游 Release 语义；glue 静 lib
  （`GLUE_SOURCES` 的 chain.c/stubs）断言保留，verbatim TU 整体（含其内 glue
  如 chroma 发布函数）走 Release 语义。
- `HlParams` 文档改 4 中止（2 可跑）；README 替身表改 1 行加 2 行；
  MANIFEST inpaint 行改"run since B3-2d"。

## 二、晚校正：上游在哪算、我们怎么对上

上游唯一写点是 `temperature.c` `reload_defaults` `:1548-1595`
（全树 grep `as_shot[]=`/`D65coeffs[]=` 写入仅此一处 + `develop.c` 的
`dt_dev_init_chroma` ones 初值；`commit_params` 只写 late 标志 `:725`，
界面更新只读）：

- D65 = bogus daylight（相机矩阵经 `conversion_matrices_rgb` 的绿归一 mul
  行），矩阵拿不到时保持初值 ones（预设 Daylight 搜索在零表下无命中）。
- as-shot = `_find_coeffs`（机内 wb → bogus → 预设 → 硬编码）绿归一；非矩阵
  支持捕获保持 ones。

转写（`TemperatureState` 加 `as_shot`/`d65_coeffs` `[f64; 4]`，双精度照上游）：

- `resolve_commit` 照上式算出（`default_coeffs` 即 `_find_coeffs` 转写已含
  预设跳过 + 硬编码回落；`bogus_daylight_wb` 即 bogus 腿），写入 state（建链
  期可见）并存进 `TemperatureCommit`。
- `process` 与 `passthrough` 从 commit 数据发布到处理期 state：commit 与
  process 各持一份 state，只写 commit 侧处理期读不到（初版链测即因此红，
  见 §6 第 5 条）。`PipeState::from_image` 初值 ones（`init_chroma` 同构）。
- `PipeState` 现 **152 字节**（原 ≤96，`+64` 两组双精度，无新填充；大小测试
  上限同步放宽到 152）。
- 与任务书读法不一致处：任务书称"D65 系数用色温、色调 → 系数加相机矩阵"，
  源码唯一写点是 bogus daylight（非某温漂 `_temp2mul` 值）——以源码为准，
  用已转写的 `bogus_daylight_wb`（见 §6 第 4 条）。

highlights 侧读法（分类型拒绝全删）：剪切腿 `:731-736`
（`enabled && late` 时 `clip * (as_shot/D65)`，double 比值收窄一次）；
对向腿 `opposed.c:239-242`（只看 late，`correction = D65/as_shot`，第四 lane
1.0，累积与输出两处 `_calc_refavg` 同传）。LCH/小波/补绘不读该对，无门。

## 三、补绘转写（新 `highlights/inpaint.rs`）

- 分派：`process` 经 `run_inpaint_leg`（行数门拆出，同 `run_laplacian_leg`
  形）：`clips = clipper * maxima[0..2] + 1.0`（`:917-919`，处理时刻最大值），
  Bayer/X-Trans 双腿。`clipper` 含 inpaint magic 0.987（转写表原有值，B3-2b
  已备）。
- 四遍逐行转写：行遍 0-1 rayon 行并行（行互斥），列遍 2-3 串行（列共享行，
  laplacian 纵向先例）；行内比值态串行，浮点逐项同序。`k & 1` 即绝对位置奇偶
  （`k` 恒非负）；Bayer `clip1` 恒读 +1 格（`:214-215`，与方向无关）；
  X-Trans 对角回落与 `roff` 符号分支逐字；`fmin/fmax` 即 `f32::min/max`。
- `roi` 恒等（补绘不在 `modify_roi_in` 的 opposed/segments 之列），`tiling`
  基准（factor 2.0/overlap 0，上游无补绘臂，零代码改动）。
- maxima 尾 `:1001-1008` 覆盖补绘（`!= laplacian/segments/opposed` 才更新）：
  旧注释误写补绘不更新，已修（`MODE_CLIP | MODE_LCH | MODE_INPAINT`）。
- 内存：零额外分配（输出面复用管线缓冲）；两组系数栈定长数组。

## 四、门限与最大绝对差（全逐位相等）

门：平均绝对差 < 1/65535、容差内占比 > 0.9999（`compare_planes`）。
补绘 56 门逐位钉死（门内 `assert_gate_bitwise`）。晚校正链：剪切 4 门逐位
钉死（min 纯函数，复审 E1 后补断言），对向 4 门 `max_abs` 实测 0
（`cbrt` 末位不钉，B3-2b 同口径）。
| 合成 Bayer（四相位 × {单通道，两通道，三通道过曝，直通} × clip{0.5,1.0}；基座 0.5/0.2 恒在线下） | 32 | 0 | 0 | 1.0 | 全等 |
| 合成 X-Trans（双原点 × 同上） | 16 | 0 | 0 | 1.0 | 全等 |
| 真瓦片单模块（4 区 × clip{0.5,1.0}；brightest/darkest 带 2 倍白点 8×8 过曝块） | 8 | 0 | 0 | 1.0 | 全等 |
| 晚校正链 rawprepare→temperature(D65-late)→highlights（4 区 × {剪切，对向} @clip 1.0；brightest/darkest 带过曝块） | 8 | 0 | 0 | 1.0 | 全等 |

链上状态同测：发布系数、四路最大值、晚校正标志（恒 true）、新发布两组数
与上游双精度精确相等（8 门逐门断言）。合成另附：unclipped 图案逐位直通断言、
maxima 相等断言。旧 160 道门（B3-2b/2c 的 clip/LCH/opposed/laplacian 对照与
链门）一个不改、照旧通过（全套终值见 §8）。

## 五、内存（推算，无实测项）

- 补绘：模块自有增量 0（行内比值态为寄存器/栈标量，无 scratch 行缓冲，
  无掩码平面）。`tiling` factor 2.0 即输入输出两平面，声明覆盖。
- 晚校正：`TemperatureCommit` 加 64 字节栈数据（`PipeState` 152 字节，
  见 §2）；堆零新增。
- 测试只用 256px 瓦片（`pipe_input(region)` 经 `RawSample::region`），单测
  试二进制单解码，无并发加载。

## 六、与任务书读法不一致处（以源码为准，共 5 处）+ 过程事故 1 起

1. 补绘更新 maxima：`:1001-1008` 的排除集是 laplacian/segments/opposed，
   补绘在更新侧——B3-2b 注释误写"补绘不更新"，本波修正（单模块对照门双边相等自证）。
2. `NDEBUG`：X-Trans 均匀对角邻域合法走到 `roff[f0][f0]`，上游 Release 以
   单位比值继续算；对照架 verbatim TU 跟 Release 语义（此前无腿走到 assert）。
3. 单模块真瓦片在 0.5/1.0 阈值下全员过线（未归一化原字 ride 双边，与小波
   真瓦片先例同构）：判别力在合成门，真瓦片是全重建覆盖。
4. D65 系数 = bogus daylight（`:1548-1595` 填充段），不是"色温色调 → 系数"在某温漂
   的值；机内系数 = 全 `_find_coeffs`（`default_coeffs`）绿归一，不止首腿。
   任务书括号内措辞与源码不合，以源码为准。
5. 发布点是 commit + process 双写：管线 commit 态与处理态分离，只写 commit
   侧处理期读不到——pair 进 `TemperatureCommit`，`process`/`passthrough`
   照 `_publish_chroma` 形发布（初版链测 as-shot 对读 ones 即此，改后 8 门绿）。
6. 全套首轮 `rawprepare_oracle` SIGSEGV：chroma 初始化的编辑吞掉了
   `run_impl` 的 `oracle_active_image` 注册行，`dt_image_cache_get` 返回 NULL
   后 `_image_set_rawcrops` 经空指针写 `p_width`（0x8）。stash 双向验证
   （HEAD oracle 10/10 过）+ 恢复该行，10/10 绿；`git diff` 全量复核其余
   hunks 无吞行。

## 七、新增测试清单（8 个）

oracle 自测 2（补绘未裁剪直通、裁剪块重建确定性双跑）；
转写单测 3（温度 commit 发布两组数、剪切腿晚校正分 lane 手算、补绘提交/
分块/直通）；
display 对照集成 2（合成 48 门、真瓦片 8 门）；
testkit 链集成 1（晚校正 8 门）。
旧测试：`untranscribed_modes` 拒绝表从 [2,4] 缩到 [4]（2 已转写，必须改）；
`d65_late_chain_refuses_typed` 改为提交矩阵（拒收已删，必须改）；其余一行未动。
演示/bench：`highlights` 在 `Scripts/rust-*.sh` 与 `apps/lightamer-cli`
零引用（grep 全仓零命中），无事可做。

## 八、验收清单（命令与输出）

- 机器守卫：`Scripts/machine-guard.sh` → 起工 `GUARD PASS (heavy=0
  free=81% …)`；全套前 `GUARD PASS (heavy=0 free=80% …)`。
- 全套：`cargo test --workspace --locked --no-fail-fast -j6` → exit 0，
  `passed=884 failed=0 ignored=7`（876 + 新增 8，见 §7；中途修掉 SEGV 一起，
  见 §6 第 6 条，数字为修后重跑终值）。
- 六 lint：`CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets --locked
  -j6 -- -D warnings -D clippy::perf -D clippy::indexing_slicing
  -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic
  -D clippy::todo -D clippy::unimplemented` → exit 0（中途修掉三组：
  similar_names×9 改名（`clips`→`lanes` 表、`clip_here/there`→上游本名
  `clip0/clip_next`）、cast_abs_to_unsigned×2 改 `unsigned_abs`、
  if_not_else×4 换臂（像素逐位不变，重跑对照确认）；复审修后又修两组：
  too_many_lines 拆链测 helper、needless_borrow×4 去多余取址）。
- 文档：`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked`
  → exit 0。格式：`cargo fmt --all --check` → 过。
- 分层/同步/命名：`cargo xtask layers`（30 crates 无违反）、
  `check-order-sync`（97 模块 OK）、`check-no-iop-names`（97 名，4 roots clean）。
- 许可：`Scripts/check-licenses.sh` → exit 0。
- 演示：五个 `Scripts/rust-*-demo.sh` → 全 exit 0（FAIL/refused 行是脚本内
  负路径自测，无测不准/MEMFAIL）。
- `tools/extract.sh highlights --check`（`LIGHTAMER_DT_REF` 指向参考克隆）
  → 31 个 `OK`；`rawprepare/hotpixels/temperature --check` → 15/12/19 个 `OK`。
- 全部瓦片过门；`max_abs` 全 0、逐位比例全 1.0（见 §4）。
- 选到分割仍分类型拒绝（单测 `untranscribed_modes` 钉 [4]）。
- 范围：`git show --name-only HEAD` 仅纪律路径；外部包零新增，
  `Cargo.lock` 零变化（新测试无新依赖）。

## 九、复审（`B3-2d-review.log`，`PASS / 1 error + 6 minor`）

只读自审（`omp -p`，钉双提交 + 上游逐行对，未构建/未测试；复审日志去首行
harness 噪音后逐字落盘）。7 条全修：

- E1：晚校正链门不断言逐位但报告称逐位 → 剪切 4 门加
  `assert_gate_bitwise` 钉死（min 纯函数，逐位有保证）；对向 4 门维持
  `assert_gate` + `max_abs` 实测 0（`cbrt` 不钉，B3-2b 同口径），报告 §4
  措辞同步。
- M1/M2：补绘上游锚行号漂移 11 处（初版凭任务书行段估算，未逐行核）→ 逐项
  `grep -n` 实证修正（interp 20-46、xtrans 48-175、Bayer 177-281、roff
  70-72、clip1 237-238、decay 244-252、对角 149-157、臂 clips 915-917、
  xtrans 派发 919-933、Bayer 派发 937-950）。
- M3：填充位置措辞 → "`temp_late` 之后 4 字节对齐填充"。
- M4：D65 段范围 → `:1548-1595` 全填充段。
- M5：maxima 自证门 → "单模块对照门"（本波无补绘链门）。
- M6：NDEBUG 断言保留范围 → 明确 glue 静 lib 保留、verbatim TU 整体走 Release。

修后重验：全套测试、lint、文档、五个演示、`--check` 四跑全重跑（§8 数字为
重跑后终值）。
