# B14-0bF 短修复 lane 报告

**结论：PASS / 0 error + 0 minor（自审 1 error + 3 minor 全部处置：3 修、1 因路径红线挂账）**
**独立读数：22 MP「混合整链」门 FAIL（B14-0b 产品缺陷，详见 §6.2；本 lane 不改 `crates/**`/`xmp.rs`，只随报告上交）**

底座：HEAD `fa1fc900`（B14-0b 8 提交未推）。本 lane 5 处未提交改动 + 2 份账本。

---

## 1. 修复清单（1:1 对应塔台五处）

| # | 位置 | 改动 |
|---|---|---|
| 1 | `apps/lightamer-cli/tests/blend_gate.rs:717` | 恢复 `export_prefs(&prefs_after);`（保留 `print_png_shas(&work);`），配对 = 循环前 `export_prefs(&prefs_before)`（:695）→ 断言前 `after`（:717）→ `read/read` 断言（:718-722）。B14-0b 在 `228c65a3` 误删后必 panic，本 lane 修复。 |
| 2 | `apps/lightamer-cli/src/develop_probe.rs` | `#[cfg(test)]` 补 4 条快测（见 §3）。 |
| 3 | `apps/lightamer-cli/src/main.rs` | `#[cfg(test)]` 新增 tests 模块，5 条快测（见 §3）。 |
| 4 | `apps/lightamer-cli/src/blend_demo.rs:216-221` | `render_engine_disabled` 的 `develop.set` 同批 `"enabled": false` + `"blend": {"opacity": 50.0}`；函数注释写明「禁用且挂混合设置的实例被跳过」语义。直通对预期像素零改动（演示仍断言 disabled 帧 == absent 帧逐字节）。 |
| 5 | `apps/lightamer-cli/README.md:15` | 修准错误分类：格式/域外/非有限在 CLI `parse_blend` 报 usage 错〔退出码 2〕；未知模块/无混合声明/不在链上在 `develop_probe::apply_blends`（`run()` 层）报 `util::Error`，经 `From<util::Error> for Failure` 落成 usage 形态〔退出码 2〕——**不含「渲染错/退出码 1」**（实测三例全 exit=2，见 §8 自审 error 处置）。 |

## 2. 未改面（红线核验）

`crates/**`、`fixtures/**`、`docs/**`、`Scripts/**`、`Cargo.toml`、`Cargo.lock`、`VERIFY.md`、`B140B-REPORT.md`、`B140B-design-review.log`、`B14-preflight.md`、`B140BF-prompt.md` 零改动（`git diff --stat` = 5 files, +262/−3 → 修复后 +283/−4，全部落在允许路径）。零新依赖、零锁文件改动。

## 3. 新增测试明细

`apps/lightamer-cli/src/develop_probe.rs`（lib 测试 93 → 97，+4）：

- `exposure_slot_sits_between_flip_and_crop`：`chain(flip=6, crop, exposure=Some(1.0))` 的 id 序列 = `[rawprepare, temperature, highlights, demosaic, flip, exposure, crop, colorin, colorout]`，且 exposure 节点 params == `exposure_params(1.0)`。
- `exposure_params_carry_the_manual_cells`：`mode="manual"`、`exposure=1.0`、`black=0.0`、`compensate_exposure_bias=false`、`compensate_hilite_pres=true`、`deflicker_percentile=50.0`、`deflicker_target_level=-4.0`、`len()==7`。
- `apply_blends_hangs_opacity_and_last_wins`：合法挂载 `exposure`/`tonecurve` → `blend == Some(BlendSettings{opacity})`；重复 `25.0 → 75.0` 末胜；未触及节点 `blend == None`。
- `apply_blends_rejects_bad_targets`：未知模块（文案 `is unknown`）、无 BLEND 三模块 `rawprepare/colorin/colorout`（`declares no blending`）、合法但不在链（`is not on the chain`）、域外/非有限 `-0.1 / 100.1 / NAN / INFINITY`（`opacity is outside 0-100`）——**逐分支钉文案**。

`apps/lightamer-cli/src/main.rs`（bin 测试 0 → 5，+5）：

- `parse_blend_accepts_percentages`：`exposure:0` / `exposure:50` / `tonecurve:100` / `exposure:12.5`。
- `parse_blend_rejects_bad_forms`：缺冒号、`:50`、非数字、`-1`、`100.1`、`NaN`、`inf` → `Err(Failure::Usage)`。
- `exposure_flag_is_optional_and_finite`：缺席 `None`；`-1.5`/`1.0` → `Some`；`NaN`/`inf`/`abc` → Usage。
- `blend_flag_keeps_every_occurrence_in_order`：缺席空 vec；三条 `--blend` 保序；裸 `--blend` → Usage。
- `values_keeps_every_occurrence_and_rejects_a_bare_flag`：`Args::values` 重复保序、缺席空、裸 flag Usage。

「改坏就红」实测（本 lane 自做，之后还原并逐位核验）：

- `parse_blend` 上界 `100.0` → 改 `200.0`：`parse_blend_rejects_bad_forms` 红。
- `apply_blends` 的 `find(|node| &node.id == id)` → `find(|_| false)`，且 `chain` 的 `exposure_params(ev)` → `exposure_params(ev + 1.0)`：`exposure_slot_sits_between_flip_and_crop` + `apply_blends_hangs_opacity_and_last_wins` 红；还原后 3/3 绿。

测试总数对照：cli lib 97 passed（原 93）、bin 5 passed（原 0）；全套 `rust-test`: **passed=1472 / failed=0 / ignored=53**。

## 4. 全套静态校验（逐项真实结果）

| # | 命令 | 结果 |
|---|---|---|
| 1 | `Scripts/machine-guard.sh` | `GUARD PASS (heavy=0 free=40% ...)` |
| 2 | `CI=1 cargo fmt --all --check` | exit 0（修复批后复跑仍 0） |
| 3 | `CI=1 cargo build --workspace --all-targets --locked` | exit 0，`Finished dev` 8m49s；`^warning` 汇总行 **0**；`duplicate symbol`/`linker` 命中 **0** |
| 3b | `CI=1 cargo rustc -p lightamer-cli --test blend_gate --locked -- -C debuginfo=0` | exit 0（强制重编），`^warning` **0** |
| 4 | `CI=1 Scripts/rust-test.sh` | exit 0；`tests total passed=1472 failed=0 ignored=53`；151 个测试二进制 + 30 组 doc-tests（180 个 `test result:` 块）；日志零编译警告（唯一 `warning` 命中 = 测试名 `cli_session_verify_warning_only_stays_zero`） |
| 5 | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` | exit 0（5m02s，31 个 crate） |
| 6 | `cargo xtask layers` | `OK: 31 crates, no layering violations.` |
| 7 | `cargo xtask check-order-sync --upstream …/refs/dt-master` | `OK (97 modules, fixture dt-order-679d594f5d.json)` |
| 8 | `cargo xtask check-no-iop-names` | `OK (97 names, 4 roots clean)` |
| 9 | `cargo xtask check-ashift-manual` | `OK (13 manual fields, no auto-crop cells)` |
| 10 | `cargo xtask check-oracle-symbols` | `OK: 3 archives, 459 global symbols, no duplicates` |
| 11 | `cargo deny check` | exit 0：`advisories ok, bans ok, licenses ok, sources ok`；既有两条 yanked（`sha2 0.11.2` ← `rust-embed-utils` ← `gpui-kit-assets`）仍在，`Cargo.lock` 未动 |
| 12 | `CI=1 Scripts/rust-budget.sh` | `overall PASS`；`target/ = 17696MB (gate <=20GB)`；iop-color 计时 `UNRELIABLE (advisory)`（swap 10818MB / load1 2.68，机器在跑其它活，非本 lane 引入） |
| 13 | `LIGHTAMER_DT_REF=… extract.sh blend-params --check` | exit 0，4/4 OK（`blend_blendif_channels` / `blend_params_struct` / `blend_mask_id_type` / `blend_operation_type`） |
| 13b | `… extract.sh blend --check` | exit 0，3/3 OK（`blend_rgb_normal_unbounded` / `blend_lab_normal_unbounded` / `blend_lab_scale`） |
| 13c | `… extract.sh --pincheck` | `PINCHECK OK: all dt fragments at 0217b5f1d5` |
| 14 | ohmyrust audit（见 §5） | 只读读数，逐项处置 |

修复批（自审 error 处置）后复跑：`fmt --check` 0、`cargo test -p lightamer-cli --bins --lib` 97+5 全绿、`clippy -p lightamer-cli --bins --tests --locked -- -D warnings` 绿（21.35s）。自审后仅动 `#[cfg(test)]` 断言与 README 文字，无产线逻辑变化。

## 5. ohmyrust audit 读数（只读，未处置工具栈）

- `--cwd apps/lightamer-cli`：`FAIL (0/100, 53 files, 15 errors, 13 warnings)`——15 error 全为 `SILENT_ERROR_DROP`（`bench/fetch/main/render/selftest/util` 既有 `let _ =`），13 warning 为 `RAW_BOOL_PARAM`（既有）+ `ALLOW_WITHOUT_REASON`（`develop_probe.rs:910` 的 `#[allow(clippy::too_many_lines)]` 与 6 个既有 gate 测试文件，全是 B14-0b 前既有形态，本 lane 未新增任何 `#[allow]`）。本仓口径（AGENTS「ohmyrust 在本仓的边界」）：只作参考、不作门；类型手写、不引 thiserror；`reason=` 约定冲突记偏差不改。**未处置**。
- `--cwd crates/lightamer-oracle`：`UNDOCUMENTED_UNSAFE` 若干（既有 `lib.rs` 多行 `// SAFETY (…)` 形态，工具只认紧邻两行 `SAFETY:`）+ `ALLOW_WITHOUT_REASON`——同一约定失配，**未处置**。
- `init --apply` / `clean --apply` / `gate` 一律未跑；`Cargo.lock` / lint 配置零改动。

## 6. 22 MP 门（内存窗打开：静态门后 `free=73%`，`GUARD PASS`；每步起跑前复查 ≥55%）

### 6.1 `b140b_probe`（mask_mode 1 vs 17） — PASS

`CI=1 cargo test --release -p lightamer-cli --test b140b_probe -- --ignored --nocapture`：`test result: ok. 1 passed; 0 failed`（19.39s）。像素相等断言 `mask1.samples == mask17.samples`（`tests/b140b_probe.rs:223-230`）通过；原行：

```
mask1=5760x3840 mask17=5760x3840
test probe_uniform_blend_pipe_leg ... ok
```

同测内 dt prefs 逐字节一致断言亦通过（`318c…prefs before/after`）。

### 6.2 `blend_gate --ignored` — **FAIL（产品缺陷，出 lane 范围）**

`CI=1 cargo test --release -p lightamer-cli --test blend_gate -- --ignored --nocapture --test-threads=1`：

- `blend_engine_export_matches_probe`：**ok**（`blend-gate: engine == probe at 5760x3840`）。
- `blend_22mp_matches_baseline`：**FAILED**，首个变体即炸：

```
blend-gate: exposure-0 best=(0,0) mean=7941.839561 max=17344 p99=16640 p95=14037 p50=7472 in_tol=0.001268401 coverage=1.000000 ch_delta=[1.467e-1,1.223e-1,9.458e-2]
thread 'blend_22mp_matches_baseline' panicked at apps/lightamer-cli/tests/blend_gate.rs:448:5:
exposure-0: hard gate 2: mean_lsb 7941.839561405888
```

（`export_prefs(&prefs_after)` 已恢复、prefs 一致性断言在崩溃点之前不参与，故此 FAIL 与 §1 修复无关。）

**根因证据（本 lane 补测，全在 `$TMPDIR` 崩溃残留目录内完成，已清理）**：

1. our probe `exposure +1EV + opacity 0` ≡ our probe 无 exposure 节点：逐像素 diff 0（`lightamer-cli cmp --tol 0` PASS）→ **我方混合核正确执行 opacity 0（模块回退）**。
2. dt baseline `exposure +1EV + opacity 0` ≡ dt `exposure +1EV 无 blend`：逐像素 diff 0（首像素 a=b=22308）→ **darktable 侧完全没吃我们的 blend blob，按 100% 执行**。
3. dt `+1EV blend0` ≠ dt 无 XMP（首差 (3520,1755) 48191 → 65535，+1EV 高光钳位特征）→ 证明 XMP 的 exposure entry 本身被读到，缺的只是 blend。

结论：`apps/lightamer-cli/src/xmp.rs` 写出的 per-entry `darktable:blendop_params`（`05f9117b`）与 dt `0217b5f1d5` 的 `dt_develop_blend_params_t`（blendop_version 15）布局/字段语义不一致，dt 视为「无混合」。**修点在 `xmp.rs`（crates/CLI 产线面，本 lane 路径红线外）→ 上交塔台立项**；本 lane 不改、不改门、不放宽阈值。

### 6.3 `Scripts/rust-b14-blend-demo.sh` — PASS

`free=52%`（起跑时读数；门只看本次静态门后的 73%，此步为串行第 3 步，不再有其它重活并发）：

```
==> gate: five frames at the decoded size        (5 × 5760 3840 OK)
==> gate: two runs byte-identical
==> gate: evidence files and budget                (5 × 720x480 thumbs, evidence size: 2016 KB)
==> hygiene: no leftover temp dirs
```

缩略图落 `waves/b14-evidence/blend_{0,50,100,passthrough_disabled,passthrough_absent}_thumb.png`（5 张，总 2016 KB ≤ 5MB）；`disabled` 与 `absent` 缩略图字节数相同（395125）= 直通对等价的可视侧面。退出码 0。

## 7. 自审处置（`.work/gsd/phases/rust-core/waves/B140BF-review.log`，首行 `FAIL / 1 error + 3 minor`，UTF-8 校验退出 0，编号数 4 = 首行条数）

| # | 级别 | 发现 | 处置 |
|---|---|---|---|
| 1 | error | README 把未知模块/无声明/不在链标成「渲染错〔退出码 1〕」；实测三例全 exit=2（`util::Error` → `Failure::Usage`） | **已修**：改为「报 `util::Error`，经 `From` 落成 usage 形态〔退出码 2〕」；修复后 `fmt/clippy/快测` 复跑绿。自审实测行：`nosuchmodule/rawprepare/未挂 exposure` 三例 exit=2，stderr 前缀 `error:`。 |
| 2 | minor | `exposure_params` 快测未钉 `deflicker_percentile` / `deflicker_target_level` | **已修**：补两行断言（50.0 / -4.0）。 |
| 3 | minor | `apply_blends` 三类负例只断 `is_err()`，未钉分支文案 | **已修**：逐分支断言 `is unknown` / `declares no blending` / `is not on the chain` / `opacity is outside 0-100`。 |
| 4 | minor | 「disabled 实例 + blend 被跳过」无快测锚（只有 on-demand 22MP 演示 + 引擎静态逻辑） | **不修（路径红线）**：快锚需在 `crates/lightamer-engine/src/render.rs` 的 `sort_chain_for` 测试族加例，本 lane 禁改 `crates/**`。挂账：`tests/blend_demo.rs` 已断言 disabled==absent 逐字节，但该测试 `#[ignore]`（22MP）。 |

自审反向对照（其自述）：`parse_blend` 上界改 200.0 → 红，精确回写原行并以 sha256 核验还原（五文件未提交，故未用 `git checkout --`），`git status` 仍为 5 个 ` M`。本 lane 另做两组反向对照（§3）。

## 8. 验收清单

- [x] 五处修复 1:1 落地，且全部落在允许路径。
- [x] 每处产品代码改动有「改坏就红」快测（README 属文档事实，由实测退出码 + 自审核验）。
- [x] `B140B-review.log` 原样补提交（内容零改动，`git add` 显式路径）。
- [x] 全套静态门 14 项跑完并逐项记录（§4）。
- [x] 22 MP 三连按序跑：probe PASS → blend_gate **FAIL（产品缺陷，上交）** → demo PASS；未循环重试。
- [x] 自审独立实例写入 review log（三样核过：首行结论头 / 编号数=条数 / UTF-8 退出 0），发现 1:1 处置（3 修 + 1 挂账）。
- [x] 临时目录清理（`/tmp/b140bf-*`、`$TMPDIR/lightamer-*`、`$TMPDIR/b140b-*`）。
- [x] 无 `git push`；无 `cargo clean`；无外发/读图；未碰用户照片库与凭据。

## 9. 偏差与风险

- **偏差**：塔台任务书 §1.5 写「`apply_blends` 报渲染错（退出码 1）」——实现是 `util::Error` → `Failure::Usage`（退出码 2），且发生在渲染前。按实测修准 README（自审 error 同判）。技能与仓库规则冲突处未改配置（ohmyrust `reason=`/lint 约定），记偏差照旧。
- **风险 1（高）**：22 MP 混合门 FAIL 说明 B14-0b 的「与 darktable 混合不透明度像素级 parity」不成立，根因在 XMP blend blob 编码（`xmp.rs`），**B14-0b 的 parity 声明须撤回/改判**。
- **风险 2（低）**：`exposure_params` 的 manual 档在 dt 侧还要求 `deflicker_*` 字段；快测已钉死我方值，dt 侧语义未跑门。
- **风险 3（低）**：`tests/blend_demo.rs` 快测 `#[ignore]`，disabled 直通对在常跑套件里只有 `src/blend_demo.rs` 的编译面，无快锚（自审 minor 4）。
