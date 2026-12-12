# B14-2ah 报告：清掉 check-no-iop-names 的最后一处红

## 0 摘要

- 时间盒：开工 20:06，评审 20:22 结束，收尾约 20:26（墙钟约 20 分钟，未超 35 分钟）。
- 提交（本地，未 push）：
  - `84f20040` `test(rust-core): pin blend mode wire names in the CLI`（`crates/lightamer-history/src/settings.rs` + `apps/lightamer-cli/src/main.rs`）
  - `35cd99f1` `docs(blend): drop the stale panel note on BlendMode::ALL`（`crates/lightamer-blend/src/lib.rs`）
  - 第三笔为报告 + 评审日志（`docs(rust-core): record the B14-2ah lane`）。
- 门回绿原文：`check-no-iop-names: OK (97 names, 4 roots clean)`（退出码 0）。
- 测试读数（改后）：
  - `CI=1 cargo test -p lightamer-history --lib --locked` → 51 passed / 0 failed（数量不变）。
  - `CI=1 cargo test -p lightamer-cli --lib --bins --locked` → lib 122 passed / bins 18 passed / 0 failed（新钉落 bins 侧，见 §1 偏差 1）。
  - `CI=1 cargo test -p lightamer-blend --locked` → 61 passed / 0 failed。
  - `CI=1 cargo fmt --all --check` → 退出码 0；rust-test 第 17 行 clippy（`-p lightamer-history -p lightamer-cli -p lightamer-blend`）→ 干净。

## 1 偏差

1. **新钉计入 bins 而非 lib**：`apps/lightamer-cli/src/main.rs` 是 bin target，`cargo test -p lightamer-cli --lib --bins` 下新测试计入 bins（17→18），lib 保持 122。任务书 §2.4 写「lib 比基线多 1」，实际是 bins 多 1，lib 不变。
2. **history 测试取名字不用 `panic!`**：任务书建议照 CLI 的 `panic!` 写法，但 `crates/lightamer-history/src/settings.rs` 的测试模块 allow 列表只有 `indexing_slicing / unwrap_used / expect_used`，没有 `clippy::panic`，而提交前 clippy 带 `-D clippy::panic`。改为 `.ok().and_then(|value| value.as_str().map(str::to_owned))` + `let Some(name) = name else { unreachable!(…) }`——取不到字符串仍硬失败，语义相同；不扩 allow 行（那在允许改动面之外）。
3. **门开工命中**（逐条抄）：`crates/lightamer-history/src/settings.rs:1329: "overlay"`，恰 1 处，与塔台读数一致；无其它文件命中。
4. 源码实读与任务书行号一致（settings.rs 测试 1311-1363、数组 1318-1331、`overlay` 1329；blend `ALL` 文档 82-85；CLI 旧测试 1816-1847）。

## 2 设计

- **§2.1 历史测试**：删十二个字面量数组，循环改 `for mode in BlendMode::ALL`，名字由 `serde_json::to_value(mode)` 的 `Value::String` 取得（原则：类型是拼写的唯一来源）。三组断言逐字保留：`Normal2` 不写 `mode` 键；其余十一模式快照文本含 `"mode":"<serde 名>"`；`from_json` 读回相等。未知名字与 `null` 被拒两条不动。文档注释改为「快照写的就是 serde 名、能读回；拼写钉在 CLI 测试」。
- **§2.2 拼写钉搬 CLI**：`blend_mode_wire_names_are_pinned` 追加在 `parse_blend_takes_an_optional_mode` 之后，十二个字面量（`normal2`…`softlight`，`ALL` 次序），先断长度，再逐项断 `to_value(mode) == json!(名字)` 与 `from_value::<BlendMode>(json!(名字)) == ALL[i]`。搬家的理由：四个核心 crate 被门扫，`overlay` 撞基线模块名；CLI 不在扫描根内、已有 `serde_json`、且这些名字正是 `--blend` 旗标的用户面写法。不引依赖（`lightamer-blend` 无 `serde_json`，把拼写钉在定义 crate 里要引依赖，本批不走）。
- **§2.3 注释**：`BlendMode::ALL` 文档去掉过时的「(the panel description arrives with the engine-command / XMP lane)」，改为「unit tests and gates iterate this, and the panel combo lists the same twelve in the same order」——面板（`BLEND_CONTROLS`，`crates/lightamer-iop-traits/src/lib.rs:316-346`）确实同名十二个、同序。

## 3 反向对照读数

- **(a) 新钉**：把 `"overlay"` 临时改成 `"overlai"` → `CI=1 cargo test -p lightamer-cli --bins blend_mode_wire_names_are_pinned --locked` 红：
  `assertion left == right failed: Overlay` / `left: String("overlay")` / `right: String("overlai")`（main.rs:1871），`test result: FAILED. 0 passed; 1 failed`。还原后 `git status --porcelain --untracked-files=no` 只剩当时未提交的注释文件。
- **(b) 历史测试非空转**：把取名字一步临时换成恒等 `"normal2"` → `CI=1 cargo test -p lightamer-history --lib blend_mode_wire_names_round_trip --locked` 红在「含 `"mode":"…"`」断言：
  `Average: {"format_version":1,"process":1,"instances":[{"module":"mod_a","multi":0,"name":null,"enabled":true,"params":{},"blend":{"opacity":50.0,"mode":"average"}}]}`（settings.rs:1334），`test result: FAILED. 0 passed; 1 failed`。还原后 `git status --porcelain --untracked-files=no` 为空（注释那笔已提交）。

## 4 评审

- 独立 omp 评审实例（`--thinking max`，任务书 `/tmp/b142ah-review-task.md`，未入仓）实跑后结论：**PASS / 0 error + 0 minor**，日志 = `.work/gsd/phases/rust-core/waves/B142AH-review.log`（由评审实例自己写）。
- 它实跑复核：门 `OK (97 names, 4 roots clean)`；history 51；cli lib 122 + bins 18；blend 61；fmt 0。自做负测（临时给 `SoftLight` 加 `#[serde(rename = "soft_light")]`）：CLI 钉在 `main.rs:1871` 以 `left: "soft_light" / right: "softlight"` 红，history 往返测试仍绿（名字随 serde 走，符合分工），随后 `git checkout --` 还原、md5 与 HEAD 同值、tracked status 干净。
- 它核门未被绕：`84f20040^..HEAD` 对 `Cargo.toml` / `Cargo.lock` / `xtask` / fixtures 零 diff；两笔 diff 无 `concat!` / `format!` / 宏 / 隐藏字面量；提交尾注仅 `refs #32`；仅本地领先、无 push。跳过项 = clippy 未独立复跑（任务书未列）、全套 / `#[ignore]` / 22MP 门按要求不跑。
- 评审时的资源注记：本机可用内存 5.4–5.5 GiB 略低于 6 GiB 门线、远程凭据本 lane 不可得；只跑定向测试，运行中未见内存压力。

## 5 技能偏差

- `ohmyrust` 的 idiomatic/lint 准则要求 `unwrap` 有理由、测试可用断言；本仓 lint 对 `clippy::panic` 的处理见 §1 偏差 2——技能建议照 CLI 用 `panic!`，本仓 `settings.rs` 测试模块未 allow 该 lint，按本仓改 `unreachable!`。
- `ohmyrust` 的 `audit` / `init` / `clean` / `gate` 按任务书不跑；`ponytail` 的最小改动原则与范围一致（只动三处 + 两个产物文件）。

## 6 遗留

- 无。门的四个扫描根全清（97 个基线名、4 个根干净）；`Cargo.toml` / `Cargo.lock` / `xtask/**` / 产品代码零改动；未 push。
- 评审日志 `B142AH-review.log` 末尾记录它自己的负测与还原；三个被评文件 md5 与 HEAD 一致，工作区无残留。
- 备注：未来若再需要在核心 crate 的测试里钉模式拼写，仍应放 CLI（或其它扫描范围外的用户面 crate），不要拼字符串绕门。
