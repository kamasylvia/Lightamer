# LICENSE-AUDIT — 许可证与依赖审计表

> **免责：这是工程核查，不是法律意见。** 结论来自对仓库文件与上游原文的逐项核对；真正的法律判断请咨询律师。

> 核查基线（2026-11-26，lane A1）：
> - 本仓库 HEAD = `a97cd47af6f550009d9bc29a7e61cbc2cbed9b74`（`git rev-parse HEAD` 亲核；计划落盘基线 `1f9c1adb` 已是三提交之前）。
> - 上游参考树 `<spike>/refs/dt-master` HEAD = `679d594f5d`（= `release-5.7.0-2234`），A-1 之后参数/顺序/版本一律钉它。
> - rawspeed 钉 `0c16fee7772594e98897bded01fc31bc3409b4cb`（A-6；`git ls-tree HEAD src/external/rawspeed` 亲核与 A-6 一致）。
> - spike 工作区（只读）：`<spike>/Cargo.toml`（Apple 能力）与 `<gpui-spike>/viewport/Cargo.toml`（视口）；仓内锁表 `.work/gsd/phases/rust-core/SPIKE-RUST-APPLE-src/Cargo.lock` 与 `.work/gsd/phases/gpui-viewport/src/Cargo.lock` 经逐项比对与外部工作区**零差集**（§4.1）。
> - 本项目许可证：`GPL-3.0-or-later`，版权持有人 2026-11-26 确认（A-3）。

---

## §1 本项目许可政策

1. **项目许可证**：`GPL-3.0-or-later`。`LICENSE` = GPLv3 全文；每个源文件头 SPDX `GPL-3.0-or-later`；第三方署名集中在 `NOTICE`。
2. **允许清单**：仓库根 `deny.toml` 的 `[licenses] allow`（SPDX 标识；旧 `Scripts/licenses-allow.txt` 的 37 种 cargo 字符串逐条映射过去，见 §18）。新增依赖的 license 必须命中清单，否则不能进 `Cargo.lock`。
3. **例外**：以下情况可走 `deny.toml` 的 `[licenses] exceptions`（按 crate 精确 pin）：① 双许可/多许可 crate，取其中与 GPL-3.0 兼容的分支（如 E1）；② 弱 copyleft（MPL-2.0 等）的新变体经核查确认兼容；③ C/C++ 库与数据包（不在 cargo 元数据里，按 §3/§6 登记，不进例外清单）。W 类「自有包缺 `license` 字段」随 spike 工作区退役（见 §18）。
   例外条目必须 pin「包名 + 允许的 SPDX」并写理由与退役条件；license 变更即失效重审。
4. **例外谁批**：用户（唯一版权人）。lane 在 issue #32 留记录；A 阶段连跑期间由 orchestrator 代记、用户事后过目。
5. **移植文件的义务**：每个从 darktable（或其它 GPL 上游）移植的源文件：保留原版权头逐字；追加一行 `Modified for Lightamer: <date> <what>`；SPDX 保持 `GPL-3.0-or-later`；有实质改写的在 `NOTICE` 登记出处与改动。
6. **机检**：`cargo deny check`（`deny.toml`：advisories/bans/licenses/sources 四项全过），退出 0 方可合入；接在 `Scripts/rust-ci-lite.sh` 原许可证检查位。旧 `Scripts/check-licenses.sh` 已在 TIDY-1 退役。

---

## §2 darktable 源码（移植源）

| 项目 | 结论 |
|---|---|
| 版本 | `679d594f5d`（A-1 钉点）；`release-5.7.0` tag 仅作对照包（A5），license 同变体 |
| 许可证 | `GPL-3.0-or-later` |
| 证据 | `LICENSE` = GPLv3 全文（首行 `GNU GENERAL PUBLIC LICENSE / Version 3, 29 June 2007`）；`src/iop/exposure.c:1-17` 头部 `either version 3 of the License, or (at your option) any later version`；`release-5.7.0` 的同文件头逐字相同（`Copyright (C) 2009-2026 darktable developers`） |
| 链接方式 | 源码级移植（逐模块转写 Rust，不链接 dt 二进制） |
| 义务 | 保留原版权头 + 逐文件 `Modified for Lightamer` 标注 + `NOTICE` 登记 |
| 兼容性 | 与本项目同变体，无冲突 |

---

## §3 rawspeed（三问）

钉住提交 `0c16fee77`（`Merge pull request #995`）。本地仓库原在 `718eae2`（spike 实验用），本波经 `git fetch origin 0c16fee7772594e98897bded01fc31bc3409b4cb` 直连取到（HTTPS 200，无需代理），以下均引该提交原文。

### Q1：到底是 LGPL-2.1-only、LGPL-2.1-or-later，还是 LGPL-3.0？

**结论：LGPL-2.1 系、or-later（记 `LGPL-2.1-or-later`）。T1 与 CORE-DESIGN 里「LGPL-3.0」一说在此提交上被证伪。**

- `LICENSE`（502 行）= LGPL Version 2.1（1999）全文，无它版。
- `README.rst:35`：`open source under the LGPL v2 license`，链接指向 `choosealicense.com/licenses/lgpl-2.1`。
- 源码头全树统计（`git grep`）：244 个文件 `version 2 of the License, or (at your option) any later version`（= LGPL-2.0-or-later 表述，涵盖 2.1）；8 个文件（`decompressors/` 下 Fuji/PanasonicV6/V7/V8 各 .cpp/.h）`version 2.1 … or (at your option) any later version`；全树**零** `version 3` 的 LGPL 声明。
- 唯一例外 `src/utilities/identify/rawspeed-identify.cpp` 是 GPL-3.0-or-later 的 darktable 自有文件（随工具链，非解码库；我们不编译 `utilities/`，无影响）。
- **不一致如实记录**：`LICENSE` 文件是 2.1 文本，多数源码头写的是 `version 2`（2.0 时代表述）；两者都是 or-later，升级路径一致，不影响结论。另：上游 master 今日是否已换 LGPL-3.0 本波未核——以钉住提交为准，不追最新。

### Q2：GPL-3.0-or-later 项目怎样合规使用？

- **静态链接（我们的方式，同 darktable）**：or-later 允许把 rawspeed 按 GPL-3.0 分发（LGPL-2.1 §3 转 GPL 选项，或直接取 later 版本），整体按 GPL-3.0-or-later 分发即合规。义务 = GPL-3.0 本体的义务：保留版权与许可声明、提供对应源码（含 rawspeed 钉住提交的源码可得性，submodule pin 即满足）。LGPL-2.1 §6 的重链接条款在转 GPL 分发后不再单独适用。
- **动态链接（备用分支，未采用）**：同样可整体按 GPL-3.0 分发；若按 LGPL-2.1 本体合规，则用共享库机制满足 §6。仅记录，不实施。

### Q3：darktable 自己怎样链接，在文档里怎么说？

- **静态编入**：`src/external/CMakeLists.txt:60` `add_subdirectory(rawspeed …)`；rawspeed 自身 `CMakeLists.txt:203` `rawspeed_add_library(rawspeed STATIC)`；`src/CMakeLists.txt:1309-1311` 经 `lib_darktable_imageio_rawspeed` 静态链入 `lib_darktable`。另 `src/external/CMakeLists.txt:63-66` 把 `data/cameras.xml` + `showcameras.xsl` 拷进 `datadir/darktable/rawspeed/`（数据文件随包分发）。
- **书面说法**：darktable 无针对 rawspeed 的单独许可声明（`README.md` 无 license 节；`LICENSE` = GPLv3 全文；各源文件头 or-later）——即以**整体 GPL-3.0-or-later 分发**涵盖 rawspeed。这正是 or-later 升级路径的实证。

### 推荐

**静态链接 + 整体 GPL-3.0-or-later，与 darktable 同构。** 理由：① or-later 升级干净，无 GPL-2.0-only 式死结；② 与上游实践一致，对照与合规论证最简；③ 薄 C ABI（`rs_open/rs_decode/rs_free`）不改变链接性质。`NOTICE` 登记条目 + 随包保留 rawspeed `LICENSE` 文本 + pin 提交可得（见 §8）。

---

## §4 spike 锁表（双工作区并集 854 项）

### §4.1 方法与计数

- 命令（只读元数据，不构建）：
  - `cargo metadata --locked --offline --format-version 1 --manifest-path …/Lightamer-rust-spike/Cargo.toml` → 103 包
  - `cargo metadata --locked --offline --format-version 1 --manifest-path …/Lightamer-gpui-spike/viewport/Cargo.toml` → 814 包
- 仓内锁与外部工作区逐 `(name, version)` 比对：两边差集都为 0。并集 854，交集 63。
- 来源：914 个非自有条目全部 `registry+https://github.com/rust-lang/crates.io-index`（crates.io），3 个自有包无 source。
- 下表证据列 `A:<行>` = Apple 锁行号，`V:<行>` = 视口锁行号（`[[package]]` 节起始行）。
- 义务码：`P` 宽松许可（NOTICE 署名即可）；`P-isc` 同左（ISC）；`PD` 公有领域类（CC0/0BSD/Unlicense/MIT-0）；`M` MPL-2.0（见 §4.2）；`U` Unicode 数据许可（见 §4.2）；`E1` 自例外（self_cell，见 §4.2）；`W` 自有包例外（见 §4.2）。链接列：registry 包一律纯 Rust 静态编入最终二进制。

| 名称 | 版本 | 锁 | 许可证 | 证据 | 来源 | 链接 | 义务 |
|---|---|---|---|---|---|---|---|
| accesskit | 0.24.1 | V | MIT OR Apache-2.0 | V:5 | https://github.com/AccessKit/accesskit | 纯 Rust 静态链接 | P |
| accesskit_atspi_common | 0.19.1 | V | MIT OR Apache-2.0 | V:15 | https://github.com/AccessKit/accesskit | 纯 Rust 静态链接 | P |
| accesskit_consumer | 0.38.0 | V | MIT OR Apache-2.0 | V:29 | https://github.com/AccessKit/accesskit | 纯 Rust 静态链接 | P |
| accesskit_macos | 0.26.3 | V | MIT OR Apache-2.0 | V:39 | https://github.com/AccessKit/accesskit | 纯 Rust 静态链接 | P |
| accesskit_unix | 0.22.1 | V | MIT OR Apache-2.0 | V:53 | https://github.com/AccessKit/accesskit | 纯 Rust 静态链接 | P |
| accesskit_windows | 0.34.0 | V | MIT OR Apache-2.0 | V:71 | https://github.com/AccessKit/accesskit | 纯 Rust 静态链接 | P |
| addr2line | 0.27.1 | V | Apache-2.0 OR MIT | V:85 | https://github.com/gimli-rs/addr2line | 纯 Rust 静态链接 | P |
| adler2 | 2.0.1 | V | 0BSD OR MIT OR Apache-2.0 | V:94 | https://github.com/oyvindln/adler2 | 纯 Rust 静态链接 | PD |
| aes | 0.8.4 | V | MIT OR Apache-2.0 | V:100 | https://github.com/RustCrypto/block-ciphers | 纯 Rust 静态链接 | P |
| ahash | 0.8.13 | V | MIT OR Apache-2.0 | V:112 | https://github.com/tkaitchuck/ahash | 纯 Rust 静态链接 | P |
| ahash | 0.8.14 | L | MIT OR Apache-2.0 | L:112 | https://github.com/tkaitchuck/ahash | 纯 Rust 静态链接 | P |
| aho-corasick | 1.1.5 | V | Unlicense OR MIT | V:127 | https://github.com/BurntSushi/aho-corasick | 纯 Rust 静态链接 | PD |
| aligned | 0.4.3 | V | MIT OR Apache-2.0 | V:136 | https://github.com/rust-embedded-community/aligned | 纯 Rust 静态链接 | P |
| aligned-vec | 0.6.4 | V | MIT | V:145 | https://github.com/sarah-ek/aligned-vec/ | 纯 Rust 静态链接 | P |
| allocator-api2 | 0.2.21 | V | MIT OR Apache-2.0 | V:154 | https://github.com/zakarumych/allocator-api2 | 纯 Rust 静态链接 | P |
| android_system_properties | 0.1.6 | V | MIT OR Apache-2.0 | V:160 | https://github.com/nical/android_system_properties | 纯 Rust 静态链接 | P |
| annotate-snippets | 0.12.18 | V | MIT OR Apache-2.0 | V:169 | https://github.com/rust-lang/annotate-snippets-rs | 纯 Rust 静态链接 | P |
| anstyle | 1.0.14 | AV | MIT OR Apache-2.0 | A:5 V:180 | https://github.com/rust-cli/anstyle.git | 纯 Rust 静态链接 | P |
| anyhow | 1.0.105 | AV | MIT OR Apache-2.0 | A:11 V:186 | https://github.com/dtolnay/anyhow | 纯 Rust 静态链接 | P |
| arbitrary | 1.5.0 | V | MIT OR Apache-2.0 | V:192 | https://github.com/rust-fuzz/arbitrary/ | 纯 Rust 静态链接 | P |
| arc-swap | 1.9.5 | V | MIT OR Apache-2.0 | V:198 | https://github.com/vorner/arc-swap | 纯 Rust 静态链接 | P |
| arg_enum_proc_macro | 0.3.4 | V | MIT | V:207 | https://github.com/lu-zero/arg_enum_proc_macro | 纯 Rust 静态链接 | P |
| arraydeque | 0.5.1 | V | MIT/Apache-2.0 | V:218 | https://github.com/andylokandy/arraydeque | 纯 Rust 静态链接 | P |
| arrayref | 0.3.9 | V | BSD-2-Clause | V:224 | https://github.com/droundy/arrayref | 纯 Rust 静态链接 | P |
| arrayvec | 0.7.8 | V | MIT OR Apache-2.0 | V:230 | https://github.com/bluss/arrayvec | 纯 Rust 静态链接 | P |
| as-raw-xcb-connection | 1.0.1 | V | MIT OR Apache-2.0 | V:236 | https://github.com/psychon/as-raw-xcb-connection | 纯 Rust 静态链接 | P |
| as-slice | 0.2.1 | V | MIT OR Apache-2.0 | V:242 | https://github.com/japaric/as-slice | 纯 Rust 静态链接 | P |
| ash | 0.38.0+1.3.281 | V | MIT OR Apache-2.0 | V:251 | https://github.com/ash-rs/ash | 纯 Rust 静态链接 | P |
| ashpd | 0.13.13 | V | MIT | V:260 | https://github.com/bilelmoussaoui/ashpd | 纯 Rust 静态链接 | P |
| askama | 0.16.1 | A | MIT OR Apache-2.0 | A:17 | https://github.com/askama-rs/askama | 纯 Rust 静态链接 | P |
| askama_derive | 0.16.1 | A | MIT OR Apache-2.0 | A:30 | https://github.com/askama-rs/askama | 纯 Rust 静态链接 | P |
| askama_macros | 0.16.1 | A | MIT OR Apache-2.0 | A:48 | https://github.com/askama-rs/askama | 纯 Rust 静态链接 | P |
| askama_parser | 0.16.1 | A | MIT OR Apache-2.0 | A:57 | https://github.com/askama-rs/askama | 纯 Rust 静态链接 | P |
| async-broadcast | 0.7.2 | V | MIT OR Apache-2.0 | V:278 | https://github.com/smol-rs/async-broadcast | 纯 Rust 静态链接 | P |
| async-channel | 2.5.0 | V | Apache-2.0 OR MIT | V:290 | https://github.com/smol-rs/async-channel | 纯 Rust 静态链接 | P |
| async-executor | 1.14.1 | V | Apache-2.0 OR MIT | V:302 | https://github.com/smol-rs/async-executor | 纯 Rust 静态链接 | P |
| async-fs | 2.2.0 | V | Apache-2.0 OR MIT | V:316 | https://github.com/smol-rs/async-fs | 纯 Rust 静态链接 | P |
| async-io | 2.6.0 | V | Apache-2.0 OR MIT | V:327 | https://github.com/smol-rs/async-io | 纯 Rust 静态链接 | P |
| async-lock | 3.5.0 | V | Apache-2.0 OR MIT | V:345 | https://github.com/smol-rs/async-lock | 纯 Rust 静态链接 | P |
| async-net | 2.0.0 | V | Apache-2.0 OR MIT | V:356 | https://github.com/smol-rs/async-net | 纯 Rust 静态链接 | P |
| async-process | 2.5.0 | V | Apache-2.0 OR MIT | V:367 | https://github.com/smol-rs/async-process | 纯 Rust 静态链接 | P |
| async-recursion | 1.2.0 | V | MIT OR Apache-2.0 | V:385 | https://github.com/dcchut/async-recursion | 纯 Rust 静态链接 | P |
| async-signal | 0.2.14 | V | Apache-2.0 OR MIT | V:396 | https://github.com/smol-rs/async-signal | 纯 Rust 静态链接 | P |
| async-task | 4.7.1 | V | Apache-2.0 OR MIT | V:414 | https://github.com/smol-rs/async-task | 纯 Rust 静态链接 | P |
| async-trait | 0.1.92 | V | MIT OR Apache-2.0 | V:420 | https://github.com/dtolnay/async-trait | 纯 Rust 静态链接 | P |
| atomic-waker | 1.1.2 | V | Apache-2.0 OR MIT | V:431 | https://github.com/smol-rs/atomic-waker | 纯 Rust 静态链接 | P |
| atspi | 0.29.0 | V | Apache-2.0 OR MIT | V:437 | https://github.com/odilia-app/atspi | 纯 Rust 静态链接 | P |
| atspi-common | 0.13.0 | V | Apache-2.0 OR MIT | V:447 | https://github.com/odilia-app/atspi | 纯 Rust 静态链接 | P |
| atspi-proxies | 0.13.0 | V | Apache-2.0 OR MIT | V:463 | https://github.com/odilia-app/atspi | 纯 Rust 静态链接 | P |
| autocfg | 1.5.1 | AV | Apache-2.0 OR MIT | A:70 V:474 | https://github.com/cuviper/autocfg | 纯 Rust 静态链接 | P |
| av-scenechange | 0.14.1 | V | MIT | V:480 | https://github.com/rust-av/av-scenechange | 纯 Rust 静态链接 | P |
| av1-grain | 0.2.5 | V | BSD-2-Clause | V:500 | https://github.com/rust-av/av1-grain | 纯 Rust 静态链接 | P |
| avif-serialize | 0.8.9 | V | BSD-3-Clause | V:514 | https://github.com/kornelski/avif-serialize | 纯 Rust 静态链接 | P |
| backtrace | 0.3.77 | V | MIT OR Apache-2.0 | V:523 | https://github.com/rust-lang/backtrace-rs | 纯 Rust 静态链接 | P |
| base62 | 2.2.6 | V | MIT | V:538 | https://github.com/fbernier/base62 | 纯 Rust 静态链接 | P |
| base64 | 0.22.1 | V | MIT OR Apache-2.0 | V:544 | https://github.com/marshallpierce/rust-base64 | 纯 Rust 静态链接 | P |
| base64 | 0.23.1 | V | MIT OR Apache-2.0 | V:550 | https://github.com/marshallpierce/rust-base64 | 纯 Rust 静态链接 | P |
| basic-toml | 0.1.10 | A | MIT OR Apache-2.0 | A:76 | https://github.com/dtolnay/basic-toml | 纯 Rust 静态链接 | P |
| bit-set | 0.10.0 | V | Apache-2.0 OR MIT | V:556 | https://github.com/contain-rs/bit-set | 纯 Rust 静态链接 | P |
| bit-vec | 0.9.1 | V | Apache-2.0 OR MIT | V:565 | https://github.com/contain-rs/bit-vec | 纯 Rust 静态链接 | P |
| bit_field | 0.10.4 | V | MIT OR Apache-2.0 | V:571 | https://github.com/phil-opp/rust-bit-field | 纯 Rust 静态链接 | P |
| bitflags | 1.3.2 | V | MIT/Apache-2.0 | V:577 | https://github.com/bitflags/bitflags | 纯 Rust 静态链接 | P |
| bitflags | 2.13.2 | AV | MIT OR Apache-2.0 | A:85 V:583 | https://github.com/bitflags/bitflags | 纯 Rust 静态链接 | P |
| bitstream-io | 4.10.0 | V | MIT/Apache-2.0 | V:589 | https://github.com/tuffy/bitstream-io | 纯 Rust 静态链接 | P |
| block | 0.1.6 | V | MIT | V:598 | http://github.com/SSheldon/rust-block | 纯 Rust 静态链接 | P |
| block-buffer | 0.10.4 | V | MIT OR Apache-2.0 | V:604 | https://github.com/RustCrypto/utils | 纯 Rust 静态链接 | P |
| block-buffer | 0.12.1 | V | MIT OR Apache-2.0 | V:613 | https://github.com/RustCrypto/utils | 纯 Rust 静态链接 | P |
| block-padding | 0.3.3 | V | MIT OR Apache-2.0 | V:622 | https://github.com/RustCrypto/utils | 纯 Rust 静态链接 | P |
| block2 | 0.5.1 | V | MIT | V:631 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| block2 | 0.6.2 | AV | MIT | A:91 V:640 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| blocking | 1.7.0 | V | Apache-2.0 OR MIT | V:649 | https://github.com/smol-rs/blocking | 纯 Rust 静态链接 | P |
| bstr | 1.14.0 | V | MIT OR Apache-2.0 | V:662 | https://github.com/BurntSushi/bstr | 纯 Rust 静态链接 | P |
| built | 0.8.1 | V | MIT | V:673 | https://github.com/lukaslueg/built | 纯 Rust 静态链接 | P |
| bumpalo | 3.20.4 | V | MIT OR Apache-2.0 | V:679 | https://github.com/fitzgen/bumpalo | 纯 Rust 静态链接 | P |
| bytemuck | 1.25.2 | V | Zlib OR Apache-2.0 OR MIT | V:685 | https://github.com/Lokathor/bytemuck | 纯 Rust 静态链接 | P |
| bytemuck_derive | 1.12.1 | V | Zlib OR Apache-2.0 OR MIT | V:694 | https://github.com/Lokathor/bytemuck | 纯 Rust 静态链接 | P |
| byteorder | 1.5.0 | V | Unlicense OR MIT | V:705 | https://github.com/BurntSushi/byteorder | 纯 Rust 静态链接 | PD |
| byteorder-lite | 0.1.0 | V | Unlicense OR MIT | V:711 | https://github.com/image-rs/byteorder-lite | 纯 Rust 静态链接 | PD |
| bytes | 1.12.2 | AV | MIT | A:100 V:717 | https://github.com/tokio-rs/bytes | 纯 Rust 静态链接 | P |
| calloop | 0.14.5 | V | MIT | V:723 | https://github.com/Smithay/calloop | 纯 Rust 静态链接 | P |
| calloop-wayland-source | 0.4.1 | V | MIT | V:735 | https://github.com/smithay/calloop-wayland-source | 纯 Rust 静态链接 | P |
| camino | 1.2.6 | A | MIT OR Apache-2.0 | A:106 | https://github.com/camino-rs/camino | 纯 Rust 静态链接 | P |
| cargo-platform | 0.3.3 | A | MIT OR Apache-2.0 | A:115 | https://github.com/rust-lang/cargo | 纯 Rust 静态链接 | P |
| cargo_metadata | 0.23.1 | A | MIT | A:125 | https://github.com/oli-obk/cargo_metadata | 纯 Rust 静态链接 | P |
| cbc | 0.1.2 | V | MIT OR Apache-2.0 | V:747 | https://github.com/RustCrypto/block-modes | 纯 Rust 静态链接 | P |
| cbindgen | 0.28.0 | V | MPL-2.0 | V:756 | https://github.com/mozilla/cbindgen | 纯 Rust 静态链接 | M |
| cc | 1.11.3 | AV | MIT OR Apache-2.0 | A:139 V:774 | https://github.com/rust-lang/cc-rs | 纯 Rust 静态链接 | P |
| cfg-if | 1.0.5 | AV | MIT OR Apache-2.0 | A:149 V:786 | https://github.com/rust-lang/cfg-if | 纯 Rust 静态链接 | P |
| cfg_aliases | 0.2.2 | V | MIT | V:792 | https://github.com/katharostech/cfg_aliases | 纯 Rust 静态链接 | P |
| chacha20 | 0.10.2 | V | MIT OR Apache-2.0 | V:798 | https://github.com/RustCrypto/stream-ciphers | 纯 Rust 静态链接 | P |
| chrono | 0.4.45 | V | MIT OR Apache-2.0 | V:809 | https://github.com/chronotope/chrono | 纯 Rust 静态链接 | P |
| cipher | 0.4.4 | V | MIT OR Apache-2.0 | V:823 | https://github.com/RustCrypto/traits | 纯 Rust 静态链接 | P |
| clap | 4.6.10 | A | MIT OR Apache-2.0 | A:155 | https://github.com/clap-rs/clap | 纯 Rust 静态链接 | P |
| clap_builder | 4.6.10 | A | MIT OR Apache-2.0 | A:165 | https://github.com/clap-rs/clap | 纯 Rust 静态链接 | P |
| clap_derive | 4.6.9 | A | MIT OR Apache-2.0 | A:176 | https://github.com/clap-rs/clap | 纯 Rust 静态链接 | P |
| clap_lex | 1.1.2 | A | MIT OR Apache-2.0 | A:188 | https://github.com/clap-rs/clap | 纯 Rust 静态链接 | P |
| cmake | 0.1.58 | L | MIT OR Apache-2.0 | L:834 | https://github.com/rust-lang/cmake-rs | 构建期依赖（调 cmake 编 rawspeed，不进产物） | P |
| cocoa | 0.25.0 | V | MIT OR Apache-2.0 | V:834 | https://github.com/servo/core-foundation-rs | 纯 Rust 静态链接 | P |
| cocoa-foundation | 0.1.2 | V | MIT OR Apache-2.0 | V:850 | https://github.com/servo/core-foundation-rs | 纯 Rust 静态链接 | P |
| codespan-reporting | 0.13.1 | V | Apache-2.0 | V:864 | https://github.com/brendanzab/codespan | 纯 Rust 静态链接 | P |
| color_quant | 1.1.0 | V | MIT | V:875 | https://github.com/image-rs/color_quant.git | 纯 Rust 静态链接 | P |
| concurrent-queue | 2.5.0 | V | Apache-2.0 OR MIT | V:881 | https://github.com/smol-rs/concurrent-queue | 纯 Rust 静态链接 | P |
| console_error_panic_hook | 0.1.7 | V | Apache-2.0/MIT | V:890 | https://github.com/rustwasm/console_error_panic_hook | 纯 Rust 静态链接 | P |
| const-oid | 0.10.3 | V | Apache-2.0 OR MIT | V:900 | https://github.com/RustCrypto/formats | 纯 Rust 静态链接 | P |
| const-random | 0.1.20 | V | MIT OR Apache-2.0 | V:906 | https://github.com/tkaitchuck/constrandom | 纯 Rust 静态链接 | P |
| const-random-macro | 0.1.18 | V | MIT OR Apache-2.0 | V:915 | https://github.com/tkaitchuck/constrandom | 纯 Rust 静态链接 | P |
| convert_case | 0.10.0 | V | MIT | V:925 | https://github.com/rutrum/convert-case | 纯 Rust 静态链接 | P |
| core-foundation | 0.10.1 | V | MIT OR Apache-2.0 | V:944 | https://github.com/servo/core-foundation-rs | 纯 Rust 静态链接 | P |
| core-foundation | 0.9.4 | V | MIT OR Apache-2.0 | V:934 | https://github.com/servo/core-foundation-rs | 纯 Rust 静态链接 | P |
| core-foundation-sys | 0.8.7 | V | MIT OR Apache-2.0 | V:954 | https://github.com/servo/core-foundation-rs | 纯 Rust 静态链接 | P |
| core-graphics | 0.23.2 | V | MIT OR Apache-2.0 | V:960 | https://github.com/servo/core-foundation-rs | 纯 Rust 静态链接 | P |
| core-graphics | 0.24.0 | V | MIT OR Apache-2.0 | V:973 | https://github.com/servo/core-foundation-rs | 纯 Rust 静态链接 | P |
| core-graphics-helmer-fork | 0.24.0 | V | MIT OR Apache-2.0 | V:986 | https://github.com/servo/core-foundation-rs | 纯 Rust 静态链接 | P |
| core-graphics-types | 0.1.3 | V | MIT OR Apache-2.0 | V:999 | https://github.com/servo/core-foundation-rs | 纯 Rust 静态链接 | P |
| core-graphics-types | 0.2.0 | V | MIT OR Apache-2.0 | V:1010 | https://github.com/servo/core-foundation-rs | 纯 Rust 静态链接 | P |
| core-text | 21.0.0 | V | MIT OR Apache-2.0 | V:1021 | https://github.com/servo/core-foundation-rs | 纯 Rust 静态链接 | P |
| core_detect | 1.0.0 | V | MIT/Apache-2.0 | V:1033 | https://github.com/thomcc/core_detect | 纯 Rust 静态链接 | P |
| core_maths | 0.1.1 | V | MIT | V:1039 | https://github.com/robertbastian/core_maths | 纯 Rust 静态链接 | P |
| cosmic-text | 0.19.0 | V | MIT OR Apache-2.0 | V:1048 | https://github.com/pop-os/cosmic-text | 纯 Rust 静态链接 | P |
| cpufeatures | 0.2.17 | V | MIT OR Apache-2.0 | V:1072 | https://github.com/RustCrypto/utils | 纯 Rust 静态链接 | P |
| cpufeatures | 0.3.1 | V | MIT OR Apache-2.0 | V:1081 | https://github.com/RustCrypto/utils | 纯 Rust 静态链接 | P |
| crc32fast | 1.5.6 | V | MIT OR Apache-2.0 | V:1090 | https://github.com/srijs/rust-crc32fast | 纯 Rust 静态链接 | P |
| crossbeam-deque | 0.8.8 | V | MIT OR Apache-2.0 | V:1099 | https://github.com/crossbeam-rs/crossbeam | 纯 Rust 静态链接 | P |
| crossbeam-epoch | 0.9.21 | V | MIT OR Apache-2.0 | V:1109 | https://github.com/crossbeam-rs/crossbeam | 纯 Rust 静态链接 | P |
| crossbeam-utils | 0.8.23 | V | MIT OR Apache-2.0 | V:1118 | https://github.com/crossbeam-rs/crossbeam | 纯 Rust 静态链接 | P |
| crunchy | 0.2.4 | V | MIT | V:1124 | https://github.com/eira-fransham/crunchy | 纯 Rust 静态链接 | P |
| crypto-common | 0.1.7 | V | MIT OR Apache-2.0 | V:1130 | https://github.com/RustCrypto/traits | 纯 Rust 静态链接 | P |
| crypto-common | 0.2.2 | V | MIT OR Apache-2.0 | V:1140 | https://github.com/RustCrypto/traits | 纯 Rust 静态链接 | P |
| ctor | 1.0.14 | V | Apache-2.0 OR MIT | V:1149 | https://github.com/mmastrac/linktime | 纯 Rust 静态链接 | P |
| data-url | 0.3.2 | V | MIT OR Apache-2.0 | V:1159 | https://github.com/servo/rust-url | 纯 Rust 静态链接 | P |
| deranged | 0.5.9 | V | MIT OR Apache-2.0 | V:1165 | https://github.com/jhpratt/deranged | 纯 Rust 静态链接 | P |
| derive_more | 2.1.1 | V | MIT | V:1171 | https://github.com/JelteF/derive_more | 纯 Rust 静态链接 | P |
| derive_more-impl | 2.1.1 | V | MIT | V:1180 | https://github.com/JelteF/derive_more | 纯 Rust 静态链接 | P |
| digest | 0.10.7 | V | MIT OR Apache-2.0 | V:1193 | https://github.com/RustCrypto/traits | 纯 Rust 静态链接 | P |
| digest | 0.11.3 | V | MIT OR Apache-2.0 | V:1204 | https://github.com/RustCrypto/traits | 纯 Rust 静态链接 | P |
| dirs | 5.0.1 | V | MIT OR Apache-2.0 | V:1215 | https://github.com/soc/dirs-rs | 纯 Rust 静态链接 | P |
| dirs | 6.0.0 | V | MIT OR Apache-2.0 | V:1224 | https://github.com/soc/dirs-rs | 纯 Rust 静态链接 | P |
| dirs-sys | 0.4.1 | V | MIT OR Apache-2.0 | V:1233 | https://github.com/dirs-dev/dirs-sys-rs | 纯 Rust 静态链接 | P |
| dirs-sys | 0.5.0 | V | MIT OR Apache-2.0 | V:1245 | https://github.com/dirs-dev/dirs-sys-rs | 纯 Rust 静态链接 | P |
| dispatch | 0.2.0 | V | MIT | V:1257 | http://github.com/SSheldon/rust-dispatch | 纯 Rust 静态链接 | P |
| dispatch2 | 0.3.1 | AV | Zlib OR Apache-2.0 OR MIT | A:194 V:1263 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| displaydoc | 0.2.7 | V | MIT OR Apache-2.0 | V:1274 | https://github.com/yaahc/displaydoc | 纯 Rust 静态链接 | P |
| dlib | 0.5.3 | V | MIT | V:1285 | https://github.com/elinorbgr/dlib | 纯 Rust 静态链接 | P |
| document-features | 0.2.12 | V | MIT OR Apache-2.0 | V:1294 | https://github.com/slint-ui/document-features | 纯 Rust 静态链接 | P |
| downcast-rs | 1.2.1 | V | MIT/Apache-2.0 | V:1303 | https://github.com/marcianx/downcast-rs | 纯 Rust 静态链接 | P |
| dunce | 1.0.5 | V | CC0-1.0 OR MIT-0 OR Apache-2.0 | V:1309 | https://gitlab.com/kornelski/dunce | 纯 Rust 静态链接 | PD |
| dwrote | 0.11.5 | V | MPL-2.0 | V:1315 | https://github.com/servo/dwrote-rs | 纯 Rust 静态链接 | M |
| dyn-clone | 1.0.20 | V | MIT OR Apache-2.0 | V:1327 | https://github.com/dtolnay/dyn-clone | 纯 Rust 静态链接 | P |
| either | 1.19.0 | V | MIT OR Apache-2.0 | V:1333 | https://github.com/rayon-rs/either | 纯 Rust 静态链接 | P |
| embed-resource | 3.0.12 | V | MIT | V:1339 | https://github.com/nabijaczleweli/rust-embed-resource | 纯 Rust 静态链接 | P |
| encoding_rs | 0.8.44 | V | (Apache-2.0 OR MIT) AND BSD-3-Clause | V:1353 | https://github.com/hsivonen/encoding_rs | 纯 Rust 静态链接 | P |
| encoding_rs_io | 0.1.8 | V | MIT OR Apache-2.0 | V:1367 | https://github.com/BurntSushi/encoding_rs_io | 纯 Rust 静态链接 | P |
| endi | 1.1.1 | V | MIT | V:1376 | https://github.com/zeenix/endi | 纯 Rust 静态链接 | P |
| enum-iterator | 2.3.0 | V | 0BSD | V:1382 | https://github.com/stephaneyfx/enum-iterator.git | 纯 Rust 静态链接 | PD |
| enum-iterator-derive | 1.5.0 | V | 0BSD | V:1391 | https://github.com/stephaneyfx/enum-iterator.git | 纯 Rust 静态链接 | PD |
| enumflags2 | 0.7.12 | V | MIT OR Apache-2.0 | V:1402 | https://github.com/meithecatte/enumflags2 | 纯 Rust 静态链接 | P |
| enumflags2_derive | 0.7.12 | V | MIT OR Apache-2.0 | V:1412 | https://github.com/meithecatte/enumflags2 | 纯 Rust 静态链接 | P |
| enumn | 0.1.14 | V | MIT OR Apache-2.0 | V:1423 | https://github.com/dtolnay/enumn | 纯 Rust 静态链接 | P |
| equator | 0.4.2 | V | MIT | V:1434 | https://github.com/sarah-ek/equator/ | 纯 Rust 静态链接 | P |
| equator-macro | 0.4.2 | V | MIT | V:1443 | https://github.com/sarah-ek/equator/ | 纯 Rust 静态链接 | P |
| equivalent | 1.0.3 | AV | Apache-2.0 OR MIT | A:204 V:1454 | https://github.com/indexmap-rs/equivalent | 纯 Rust 静态链接 | P |
| errno | 0.3.15 | AV | MIT OR Apache-2.0 | A:210 V:1460 | https://github.com/lambda-fairy/rust-errno | 纯 Rust 静态链接 | P |
| etagere | 0.2.15 | V | MIT/Apache-2.0 | V:1470 | https://github.com/nical/etagere | 纯 Rust 静态链接 | P |
| euclid | 0.22.14 | V | MIT OR Apache-2.0 | V:1480 | https://github.com/servo/euclid | 纯 Rust 静态链接 | P |
| event-listener | 5.4.2 | V | Apache-2.0 OR MIT | V:1489 | https://github.com/smol-rs/event-listener | 纯 Rust 静态链接 | P |
| event-listener-strategy | 0.5.4 | V | Apache-2.0 OR MIT | V:1499 | https://github.com/smol-rs/event-listener-strategy | 纯 Rust 静态链接 | P |
| exr | 1.74.3 | V | BSD-3-Clause | V:1509 | https://github.com/johannesvollmer/exrs | 纯 Rust 静态链接 | P |
| fallible-iterator | 0.3.0 | L | MIT/Apache-2.0 | L:1526 | https://github.com/sfackler/rust-fallible-iterator | 纯 Rust 静态链接 | P |
| fallible-streaming-iterator | 0.1.9 | L | MIT/Apache-2.0 | L:1532 | https://github.com/sfackler/rust-fallible-streaming-iterator | 纯 Rust 静态链接 | P |
| fastrand | 2.5.0 | AV | Apache-2.0 OR MIT | A:220 V:1525 | https://github.com/smol-rs/fastrand | 纯 Rust 静态链接 | P |
| fax | 0.2.7 | V | MIT | V:1531 | https://github.com/pdf-rs/fax | 纯 Rust 静态链接 | P |
| fdeflate | 0.3.7 | V | MIT OR Apache-2.0 | V:1537 | https://github.com/image-rs/fdeflate | 纯 Rust 静态链接 | P |
| filedescriptor | 0.8.3 | V | MIT | V:1546 | https://github.com/wezterm/wezterm | 纯 Rust 静态链接 | P |
| find-msvc-tools | 0.1.15 | AV | MIT OR Apache-2.0 | A:226 V:1557 | https://github.com/rust-lang/cc-rs | 纯 Rust 静态链接 | P |
| flate2 | 1.1.11 | V | MIT OR Apache-2.0 | V:1563 | https://github.com/rust-lang/flate2-rs | 纯 Rust 静态链接 | P |
| float-cmp | 0.9.0 | V | MIT | V:1574 | https://github.com/mikedilger/float-cmp | 纯 Rust 静态链接 | P |
| float-ord | 0.3.2 | V | MIT / Apache-2.0 | V:1580 | https://github.com/notriddle/rust-float-ord | 纯 Rust 静态链接 | P |
| fluent-uri | 0.1.4 | V | MIT | V:1586 | https://github.com/yescallop/fluent-uri-rs | 纯 Rust 静态链接 | P |
| flume | 0.12.0 | V | Apache-2.0/MIT | V:1595 | https://github.com/zesterer/flume | 纯 Rust 静态链接 | P |
| fnv | 1.0.7 | V | Apache-2.0 / MIT | V:1606 | https://github.com/servo/rust-fnv | 纯 Rust 静态链接 | P |
| foldhash | 0.2.0 | V | Zlib | V:1612 | https://github.com/orlp/foldhash | 纯 Rust 静态链接 | P |
| font-types | 0.11.3 | V | MIT OR Apache-2.0 | V:1618 | https://github.com/googlefonts/fontations | 纯 Rust 静态链接 | P |
| font-types | 0.12.7 | V | MIT OR Apache-2.0 | V:1627 | https://github.com/googlefonts/fontations | 纯 Rust 静态链接 | P |
| fontconfig-parser | 0.5.8 | V | MIT | V:1636 | https://github.com/Riey/fontconfig-parser | 纯 Rust 静态链接 | P |
| fontdb | 0.23.0 | V | MIT | V:1645 | https://github.com/RazrFalcon/fontdb | 纯 Rust 静态链接 | P |
| foreign-types | 0.5.0 | V | MIT/Apache-2.0 | V:1659 | https://github.com/sfackler/foreign-types | 纯 Rust 静态链接 | P |
| foreign-types-macros | 0.2.4 | V | MIT/Apache-2.0 | V:1669 | https://github.com/sfackler/foreign-types | 纯 Rust 静态链接 | P |
| foreign-types-shared | 0.3.1 | V | MIT/Apache-2.0 | V:1680 | https://github.com/sfackler/foreign-types | 纯 Rust 静态链接 | P |
| form_urlencoded | 1.2.3 | V | MIT OR Apache-2.0 | V:1686 | https://github.com/servo/rust-url | 纯 Rust 静态链接 | P |
| freetype-sys | 0.20.1 | V | MIT | V:1695 | https://github.com/PistonDevelopers/freetype-sys.git | 纯 Rust 静态链接 | P |
| fs-err | 3.3.2 | A | MIT OR Apache-2.0 | A:232 | https://github.com/andrewhickman/fs-err | 纯 Rust 静态链接 | P |
| futf | 0.1.5 | V | MIT / Apache-2.0 | V:1706 | https://github.com/servo/futf | 纯 Rust 静态链接 | P |
| futures | 0.3.34 | V | MIT OR Apache-2.0 | V:1716 | https://github.com/rust-lang/futures-rs | 纯 Rust 静态链接 | P |
| futures-channel | 0.3.34 | V | MIT OR Apache-2.0 | V:1731 | https://github.com/rust-lang/futures-rs | 纯 Rust 静态链接 | P |
| futures-core | 0.3.34 | V | MIT OR Apache-2.0 | V:1741 | https://github.com/rust-lang/futures-rs | 纯 Rust 静态链接 | P |
| futures-executor | 0.3.34 | V | MIT OR Apache-2.0 | V:1747 | https://github.com/rust-lang/futures-rs | 纯 Rust 静态链接 | P |
| futures-io | 0.3.34 | V | MIT OR Apache-2.0 | V:1758 | https://github.com/rust-lang/futures-rs | 纯 Rust 静态链接 | P |
| futures-lite | 2.6.1 | V | Apache-2.0 OR MIT | V:1764 | https://github.com/smol-rs/futures-lite | 纯 Rust 静态链接 | P |
| futures-macro | 0.3.34 | V | MIT OR Apache-2.0 | V:1777 | https://github.com/rust-lang/futures-rs | 纯 Rust 静态链接 | P |
| futures-sink | 0.3.34 | V | MIT OR Apache-2.0 | V:1788 | https://github.com/rust-lang/futures-rs | 纯 Rust 静态链接 | P |
| futures-task | 0.3.34 | V | MIT OR Apache-2.0 | V:1794 | https://github.com/rust-lang/futures-rs | 纯 Rust 静态链接 | P |
| futures-util | 0.3.34 | V | MIT OR Apache-2.0 | V:1800 | https://github.com/rust-lang/futures-rs | 纯 Rust 静态链接 | P |
| generic-array | 0.14.7 | V | MIT | V:1817 | https://github.com/fizyk20/generic-array.git | 纯 Rust 静态链接 | P |
| gethostname | 1.1.0 | V | Apache-2.0 | V:1827 | https://codeberg.org/swsnr/gethostname.rs.git | 纯 Rust 静态链接 | P |
| getrandom | 0.2.17 | V | MIT OR Apache-2.0 | V:1837 | https://github.com/rust-random/getrandom | 纯 Rust 静态链接 | P |
| getrandom | 0.3.4 | V | MIT OR Apache-2.0 | V:1850 | https://github.com/rust-random/getrandom | 纯 Rust 静态链接 | P |
| getrandom | 0.4.3 | AV | MIT OR Apache-2.0 | A:241 V:1864 | https://github.com/rust-random/getrandom | 纯 Rust 静态链接 | P |
| gif | 0.13.3 | V | MIT OR Apache-2.0 | V:1878 | https://github.com/image-rs/image-gif | 纯 Rust 静态链接 | P |
| gif | 0.14.2 | V | MIT OR Apache-2.0 | V:1888 | https://github.com/image-rs/image-gif | 纯 Rust 静态链接 | P |
| gimli | 0.34.0 | V | MIT OR Apache-2.0 | V:1898 | https://github.com/gimli-rs/gimli | 纯 Rust 静态链接 | P |
| gl_generator | 0.14.0 | V | Apache-2.0 | V:1904 | https://github.com/brendanzab/gl-rs/ | 纯 Rust 静态链接 | P |
| glob | 0.3.4 | AV | MIT OR Apache-2.0 | A:252 V:1915 | https://github.com/rust-lang/glob | 纯 Rust 静态链接 | P |
| globset | 0.4.22 | V | Unlicense OR MIT | V:1921 | https://github.com/BurntSushi/ripgrep/tree/master/crates/globset | 纯 Rust 静态链接 | PD |
| globwalk | 0.8.1 | V | MIT | V:1934 | https://github.com/gilnaa/globwalk | 纯 Rust 静态链接 | P |
| glow | 0.17.0 | V | MIT OR Apache-2.0 OR Zlib | V:1945 | https://github.com/grovesNL/glow | 纯 Rust 静态链接 | P |
| glutin_wgl_sys | 0.6.1 | V | Apache-2.0 | V:1957 | https://github.com/rust-windowing/glutin | 纯 Rust 静态链接 | P |
| goblin | 0.8.2 | A | MIT | A:258 | https://github.com/m4b/goblin | 纯 Rust 静态链接 | P |
| gpu-allocator | 0.28.0 | V | MIT OR Apache-2.0 | V:1966 | https://github.com/Traverse-Research/gpu-allocator | 纯 Rust 静态链接 | P |
| gpui-base | 0.11.0 | V | Apache-2.0 | V:1980 | https://github.com/longbridge/gpui-kit | 纯 Rust 静态链接 | P |
| gpui-component | 0.11.0 | V | Apache-2.0 | V:2024 | https://github.com/longbridge/gpui-kit | 纯 Rust 静态链接 | P |
| gpui-component-macros | 0.11.0 | V | Apache-2.0 | V:2072 | (none) | 纯 Rust 静态链接 | P |
| gpui-fast | 0.1.19 | V | Apache-2.0 | V:2084 | https://github.com/longbridge/gpui-fast | 纯 Rust 静态链接 | P |
| gpui-fast-apple | 0.1.19 | V | Apache-2.0 | V:2151 | https://github.com/longbridge/gpui-fast | 纯 Rust 静态链接 | P |
| gpui-fast-linux | 0.1.19 | V | Apache-2.0 | V:2191 | https://github.com/longbridge/gpui-fast | 纯 Rust 静态链接 | P |
| gpui-fast-macos | 0.1.19 | V | Apache-2.0 | V:2236 | https://github.com/longbridge/gpui-fast | 纯 Rust 静态链接 | P |
| gpui-fast-macros | 0.1.19 | V | Apache-2.0 | V:2278 | https://github.com/longbridge/gpui-fast | 纯 Rust 静态链接 | P |
| gpui-fast-platform | 0.1.19 | V | Apache-2.0 | V:2290 | https://github.com/longbridge/gpui-fast | 纯 Rust 静态链接 | P |
| gpui-fast-scheduler | 0.1.19 | V | Apache-2.0 | V:2306 | https://github.com/longbridge/gpui-fast | 纯 Rust 静态链接 | P |
| gpui-fast-web | 0.1.19 | V | Apache-2.0 | V:2322 | https://github.com/longbridge/gpui-fast | 纯 Rust 静态链接 | P |
| gpui-fast-wgpu | 0.1.19 | V | Apache-2.0 | V:2352 | https://github.com/longbridge/gpui-fast | 纯 Rust 静态链接 | P |
| gpui-fast-windows | 0.1.19 | V | Apache-2.0 | V:2380 | https://github.com/longbridge/gpui-fast | 纯 Rust 静态链接 | P |
| gpui-kit | 0.11.0 | V | Apache-2.0 | V:2410 | https://github.com/longbridge/gpui-kit | 纯 Rust 静态链接 | P |
| gpui-kit-assets | 0.11.0 | V | Apache-2.0 | V:2428 | https://github.com/longbridge/gpui-kit | 纯 Rust 静态链接 | P |
| gpui-pre | 0.3.14 | V | Apache-2.0 | V:2444 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-pre-apple | 0.3.14 | V | Apache-2.0 | V:2511 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-pre-collections | 0.3.14 | V | Apache-2.0 | V:2551 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-pre-derive-refineable | 0.3.14 | V | Apache-2.0 | V:2562 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-pre-http-client | 0.3.14 | V | Apache-2.0 | V:2573 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-pre-ios | 0.3.14 | V | Apache-2.0 | V:2591 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-pre-linux | 0.3.14 | V | Apache-2.0 | V:2613 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-pre-macos | 0.3.14 | V | Apache-2.0 | V:2658 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-pre-macros | 0.3.14 | V | Apache-2.0 | V:2700 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-pre-platform | 0.3.14 | V | Apache-2.0 | V:2713 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-pre-refineable | 0.3.14 | V | Apache-2.0 | V:2729 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-pre-reqwest | 0.12.15 | V | MIT OR Apache-2.0 | V:2738 | https://github.com/seanmonstar/reqwest | 纯 Rust 静态链接 | P |
| gpui-pre-scheduler | 0.3.14 | V | Apache-2.0 | V:2788 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-pre-shared-string | 0.3.14 | V | Apache-2.0 | V:2805 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-pre-sum-tree | 0.3.14 | V | Apache-2.0 | V:2816 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-pre-util | 0.3.14 | V | Apache-2.0 | V:2828 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-pre-web | 0.3.14 | V | Apache-2.0 | V:2839 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-pre-wgpu | 0.3.14 | V | Apache-2.0 | V:2869 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-pre-windows | 0.3.14 | V | Apache-2.0 | V:2897 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-pre-ztracing | 0.3.14 | V | Apache-2.0 | V:2927 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-pre-ztracing-macro | 0.3.14 | V | Apache-2.0 | V:2937 | https://github.com/zed-industries/zed | 纯 Rust 静态链接 | P |
| gpui-viewport-spike | 0.1.0 | V | (empty) | V:2943 | (workspace) | 项目源码 | W |
| granit-parser | 1.3.0 | V | MIT OR Apache-2.0 | V:2959 | https://github.com/bourumir-wyngs/granit-parser | 纯 Rust 静态链接 | P |
| h2 | 0.4.21 | V | MIT | V:2969 | https://github.com/hyperium/h2 | 纯 Rust 静态链接 | P |
| half | 2.7.1 | V | MIT OR Apache-2.0 | V:2988 | https://github.com/VoidStarKat/half-rs | 纯 Rust 静态链接 | P |
| harfrust | 0.5.2 | V | MIT | V:3000 | https://github.com/harfbuzz/harfrust | 纯 Rust 静态链接 | P |
| hash32 | 0.3.1 | V | MIT OR Apache-2.0 | V:3013 | https://github.com/japaric/hash32 | 纯 Rust 静态链接 | P |
| hashbrown | 0.14.5 | V | MIT OR Apache-2.0 | V:3022 | https://github.com/rust-lang/hashbrown | 纯 Rust 静态链接 | P |
| hashbrown | 0.16.1 | V | MIT OR Apache-2.0 | V:3028 | https://github.com/rust-lang/hashbrown | 纯 Rust 静态链接 | P |
| hashbrown | 0.17.2 | AV | MIT OR Apache-2.0 | A:269 V:3039 | https://github.com/rust-lang/hashbrown | 纯 Rust 静态链接 | P |
| heapless | 0.9.4 | V | MIT OR Apache-2.0 | V:3048 | https://github.com/rust-embedded/heapless | 纯 Rust 静态链接 | P |
| heck | 0.4.1 | V | MIT OR Apache-2.0 | V:3058 | https://github.com/withoutboats/heck | 纯 Rust 静态链接 | P |
| heck | 0.5.0 | AV | MIT OR Apache-2.0 | A:275 V:3064 | https://github.com/withoutboats/heck | 纯 Rust 静态链接 | P |
| hermit-abi | 0.5.3 | V | MIT OR Apache-2.0 | V:3070 | https://github.com/hermit-os/hermit-rs | 纯 Rust 静态链接 | P |
| hex | 0.4.3 | V | MIT OR Apache-2.0 | V:3076 | https://github.com/KokaKiwi/rust-hex | 纯 Rust 静态链接 | P |
| hkdf | 0.12.4 | V | MIT OR Apache-2.0 | V:3082 | https://github.com/RustCrypto/KDFs/ | 纯 Rust 静态链接 | P |
| hmac | 0.12.1 | V | MIT OR Apache-2.0 | V:3091 | https://github.com/RustCrypto/MACs | 纯 Rust 静态链接 | P |
| html5ever | 0.27.0 | V | MIT OR Apache-2.0 | V:3100 | https://github.com/servo/html5ever | 纯 Rust 静态链接 | P |
| http | 1.5.0 | V | MIT OR Apache-2.0 | V:3114 | https://github.com/hyperium/http | 纯 Rust 静态链接 | P |
| http-body | 1.1.0 | V | MIT | V:3124 | https://github.com/hyperium/http-body | 纯 Rust 静态链接 | P |
| http-body-util | 0.1.5 | V | MIT | V:3134 | https://github.com/hyperium/http-body | 纯 Rust 静态链接 | P |
| httparse | 1.10.1 | V | MIT OR Apache-2.0 | V:3147 | https://github.com/seanmonstar/httparse | 纯 Rust 静态链接 | P |
| hybrid-array | 0.4.15 | V | MIT OR Apache-2.0 | V:3153 | https://github.com/RustCrypto/hybrid-array | 纯 Rust 静态链接 | P |
| hyper | 1.13.0 | V | MIT | V:3162 | https://github.com/hyperium/hyper | 纯 Rust 静态链接 | P |
| hyper-rustls | 0.27.10 | V | Apache-2.0 OR ISC OR MIT | V:3183 | https://github.com/rustls/hyper-rustls | 纯 Rust 静态链接 | P-isc |
| hyper-util | 0.1.21 | V | MIT | V:3199 | https://github.com/hyperium/hyper-util | 纯 Rust 静态链接 | P |
| iana-time-zone | 0.1.65 | V | MIT OR Apache-2.0 | V:3220 | https://github.com/strawlab/iana-time-zone | 纯 Rust 静态链接 | P |
| iana-time-zone-haiku | 0.1.2 | V | MIT OR Apache-2.0 | V:3235 | https://github.com/strawlab/iana-time-zone | 纯 Rust 静态链接 | P |
| icu_collections | 2.4.0 | V | Unicode-3.0 | V:3244 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| icu_locale_core | 2.4.0 | V | Unicode-3.0 | V:3258 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| icu_locale_fallback | 2.4.0 | V | Unicode-3.0 | V:3272 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| icu_locale_fallback_data | 2.4.0 | V | Unicode-3.0 | V:3286 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| icu_normalizer | 2.4.0 | V | Unicode-3.0 | V:3292 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| icu_normalizer_data | 2.4.0 | V | Unicode-3.0 | V:3306 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| icu_properties | 2.4.0 | V | Unicode-3.0 | V:3312 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| icu_properties_data | 2.4.0 | V | Unicode-3.0 | V:3327 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| icu_provider | 2.4.0 | V | Unicode-3.0 | V:3333 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| icu_segmenter | 2.4.0 | V | Unicode-3.0 | V:3350 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| icu_segmenter_data | 2.4.0 | V | Unicode-3.0 | V:3367 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| idna | 1.1.0 | V | MIT OR Apache-2.0 | V:3373 | https://github.com/servo/rust-url/ | 纯 Rust 静态链接 | P |
| idna_adapter | 1.2.2 | V | Apache-2.0 OR MIT | V:3384 | https://github.com/hsivonen/idna_adapter | 纯 Rust 静态链接 | P |
| ignore | 0.4.35 | V | Unlicense OR MIT | V:3394 | https://github.com/BurntSushi/ripgrep/tree/master/crates/ignore | 纯 Rust 静态链接 | PD |
| image | 0.25.10 | V | MIT OR Apache-2.0 | V:3410 | https://github.com/image-rs/image | 纯 Rust 静态链接 | P |
| image-webp | 0.2.4 | V | MIT OR Apache-2.0 | V:3433 | https://github.com/image-rs/image-webp | 纯 Rust 静态链接 | P |
| imagesize | 0.13.0 | V | MIT | V:3443 | https://github.com/Roughsketch/imagesize | 纯 Rust 静态链接 | P |
| imagesize | 0.14.0 | V | MIT | V:3449 | https://github.com/Roughsketch/imagesize | 纯 Rust 静态链接 | P |
| imgref | 1.12.3 | V | CC0-1.0 OR Apache-2.0 | V:3455 | https://github.com/kornelski/imgref | 纯 Rust 静态链接 | PD |
| indexmap | 2.14.2 | AV | Apache-2.0 OR MIT | A:281 V:3461 | https://github.com/indexmap-rs/indexmap | 纯 Rust 静态链接 | P |
| inotify | 0.11.5 | V | ISC | V:3473 | https://github.com/hannobraun/inotify-rs | 纯 Rust 静态链接 | P-isc |
| inotify-sys | 0.1.8 | V | ISC | V:3484 | https://github.com/hannobraun/inotify-sys | 纯 Rust 静态链接 | P-isc |
| inout | 0.1.4 | V | MIT OR Apache-2.0 | V:3493 | https://github.com/RustCrypto/utils | 纯 Rust 静态链接 | P |
| instant | 0.1.13 | V | BSD-3-Clause | V:3503 | https://github.com/sebcrozet/instant | 纯 Rust 静态链接 | P |
| interpolate_name | 0.2.4 | V | MIT | V:3515 | https://github.com/lu-zero/interpolate_name | 纯 Rust 静态链接 | P |
| inventory | 0.3.25 | V | MIT OR Apache-2.0 | V:3526 | https://github.com/dtolnay/inventory | 纯 Rust 静态链接 | P |
| ipnet | 2.12.2 | V | MIT OR Apache-2.0 | V:3535 | https://github.com/krisprice/ipnet | 纯 Rust 静态链接 | P |
| is-docker | 0.2.0 | V | MIT | V:3541 | https://github.com/TheLarkInn/is-docker | 纯 Rust 静态链接 | P |
| is-wsl | 0.4.0 | V | MIT | V:3550 | https://github.com/TheLarkInn/is-wsl | 纯 Rust 静态链接 | P |
| itertools | 0.11.0 | V | MIT OR Apache-2.0 | V:3560 | https://github.com/rust-itertools/itertools | 纯 Rust 静态链接 | P |
| itertools | 0.13.0 | V | MIT OR Apache-2.0 | V:3569 | https://github.com/rust-itertools/itertools | 纯 Rust 静态链接 | P |
| itertools | 0.14.0 | V | MIT OR Apache-2.0 | V:3578 | https://github.com/rust-itertools/itertools | 纯 Rust 静态链接 | P |
| itoa | 1.0.19 | AV | MIT OR Apache-2.0 | A:293 V:3587 | https://github.com/dtolnay/itoa | 纯 Rust 静态链接 | P |
| jpeg-encoder | 0.7.1 | L | (MIT OR Apache-2.0) AND IJG | L:3691 | https://github.com/vstroebel/jpeg-encoder | 测试期依赖（JPEG 夹具合成，不进产物） | P |
| jiff | 1.0.3 | V | Unlicense OR MIT | V:3593 | https://github.com/BurntSushi/jiff | 纯 Rust 静态链接 | PD |
| jiff-core | 1.0.2 | V | Unlicense OR MIT | V:3611 | https://github.com/BurntSushi/jiff | 纯 Rust 静态链接 | PD |
| jiff-static | 1.0.3 | V | Unlicense OR MIT | V:3620 | https://github.com/BurntSushi/jiff | 纯 Rust 静态链接 | PD |
| jiff-tzdb | 1.0.0 | V | Unlicense OR MIT | V:3632 | https://github.com/BurntSushi/jiff | 纯 Rust 静态链接 | PD |
| jiff-tzdb-platform | 1.0.0 | V | Unlicense OR MIT | V:3638 | https://github.com/BurntSushi/jiff | 纯 Rust 静态链接 | PD |
| jni-sys | 0.3.1 | V | MIT OR Apache-2.0 | V:3647 | https://github.com/jni-rs/jni-sys | 纯 Rust 静态链接 | P |
| jni-sys | 0.4.1 | V | MIT OR Apache-2.0 | V:3656 | https://github.com/jni-rs/jni-sys | 纯 Rust 静态链接 | P |
| jni-sys-macros | 0.4.1 | V | MIT OR Apache-2.0 | V:3665 | https://github.com/jni-rs/jni-sys | 纯 Rust 静态链接 | P |
| jobserver | 0.1.35 | V | MIT OR Apache-2.0 | V:3675 | https://github.com/rust-lang/jobserver-rs | 纯 Rust 静态链接 | P |
| js-sys | 0.3.107 | V | MIT OR Apache-2.0 | V:3685 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/js-sys | 纯 Rust 静态链接 | P |
| kamadak-exif | 0.6.2 | L | BSD-2-Clause | L:3708 | https://github.com/kamadak/exif-rs | 纯 Rust 静态链接 | P |
| khronos-egl | 6.0.0 | V | MIT/Apache-2.0 | V:3696 | https://github.com/timothee-haudebourg/khronos-egl | 纯 Rust 静态链接 | P |
| khronos_api | 3.1.0 | V | Apache-2.0 | V:3707 | https://github.com/brendanzab/gl-rs/ | 纯 Rust 静态链接 | P |
| kqueue | 1.2.1 | V | MIT | V:3713 | https://gitlab.com/rust-kqueue/rust-kqueue | 纯 Rust 静态链接 | P |
| kqueue-sys | 1.1.2 | V | MIT | V:3723 | https://gitlab.com/rust-kqueue/rust-kqueue-sys | 纯 Rust 静态链接 | P |
| kurbo | 0.11.3 | V | Apache-2.0 OR MIT | V:3733 | https://github.com/linebender/kurbo | 纯 Rust 静态链接 | P |
| kurbo | 0.13.1 | V | Apache-2.0 OR MIT | V:3744 | https://github.com/linebender/kurbo | 纯 Rust 静态链接 | P |
| lazy_static | 1.5.1 | V | MIT OR Apache-2.0 | V:3756 | https://github.com/rust-lang-nursery/lazy-static.rs | 纯 Rust 静态链接 | P |
| lebe | 0.5.3 | V | BSD-3-Clause | V:3762 | https://github.com/johannesvollmer/lebe | 纯 Rust 静态链接 | P |
| libc | 0.2.191 | AV | MIT OR Apache-2.0 | A:299 V:3768 | https://github.com/rust-lang/libc | 纯 Rust 静态链接 | P |
| libfuzzer-sys | 0.4.13 | V | (MIT OR Apache-2.0) AND NCSA | V:3774 | https://github.com/rust-fuzz/libfuzzer | 纯 Rust 静态链接 | P |
| libloading | 0.8.9 | V | ISC | V:3784 | https://github.com/nagisa/rust_libloading/ | 纯 Rust 静态链接 | P-isc |
| libm | 0.2.16 | V | MIT | V:3794 | https://github.com/rust-lang/compiler-builtins | 纯 Rust 静态链接 | P |
| libredox | 0.1.25 | V | MIT | V:3800 | https://gitlab.redox-os.org/redox-os/libredox.git | 纯 Rust 静态链接 | P |
| libsqlite3-sys | 0.40.0 | L | MIT | L:3806 | https://github.com/rusqlite/rusqlite | C bundled 静态链接（SQLite amalgamation 公有领域） | P |
| lightamer-bridge | 0.1.0 | A | (empty) | A:305 | (workspace) | 项目源码 | W |
| lightamer-rust-spike | 0.1.0 | A | (empty) | A:316 | (workspace) | 项目源码 | W |
| linebender_resource_handle | 0.1.1 | V | Apache-2.0 OR MIT | V:3809 | https://github.com/linebender/raw_resource_handle | 纯 Rust 静态链接 | P |
| link-section | 0.19.4 | V | Apache-2.0 OR MIT | V:3815 | https://github.com/mmastrac/linktime | 纯 Rust 静态链接 | P |
| linktime-proc-macro | 0.2.3 | V | Apache-2.0 OR MIT | V:3821 | https://github.com/mmastrac/linktime | 纯 Rust 静态链接 | P |
| linux-raw-sys | 0.12.1 | AV | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | A:333 V:3827 | https://github.com/sunfishcode/linux-raw-sys | 纯 Rust 静态链接 | P |
| litemap | 0.8.3 | V | Unicode-3.0 | V:3833 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| litrs | 1.1.0 | V | MIT OR Apache-2.0 | V:3839 | https://github.com/LukasKalbertodt/litrs | 纯 Rust 静态链接 | P |
| lock_api | 0.4.14 | V | MIT OR Apache-2.0 | V:3845 | https://github.com/Amanieu/parking_lot | 纯 Rust 静态链接 | P |
| log | 0.4.35 | AV | MIT OR Apache-2.0 | A:339 V:3854 | https://github.com/rust-lang/log | 纯 Rust 静态链接 | P |
| loop9 | 0.1.5 | V | MIT | V:3863 | https://gitlab.com/kornelski/loop9.git | 纯 Rust 静态链接 | P |
| lru-slab | 0.1.3 | V | MIT OR Apache-2.0 OR Zlib | V:3872 | https://github.com/Ralith/lru-slab | 纯 Rust 静态链接 | P |
| lsp-types | 0.97.0 | V | MIT | V:3878 | https://github.com/gluon-lang/lsp-types | 纯 Rust 静态链接 | P |
| lyon_geom | 1.0.20 | V | MIT OR Apache-2.0 | V:3891 | https://github.com/nical/lyon | 纯 Rust 静态链接 | P |
| lyon_path | 1.0.19 | V | MIT OR Apache-2.0 | V:3902 | https://github.com/nical/lyon | 纯 Rust 静态链接 | P |
| mac | 0.1.1 | V | MIT/Apache-2.0 | V:3912 | https://github.com/reem/rust-mac.git | 纯 Rust 静态链接 | P |
| mac-notification-sys | 0.6.15 | V | MIT/Apache-2.0 | V:3918 | https://github.com/h4llow3En/mac-notification-sys | 纯 Rust 静态链接 | P |
| mach2 | 0.6.0 | V | BSD-2-Clause OR MIT OR Apache-2.0 | V:3932 | https://github.com/JohnTitor/mach2 | 纯 Rust 静态链接 | P |
| malloc_buf | 0.0.6 | V | MIT | V:3938 | https://github.com/SSheldon/malloc_buf | 纯 Rust 静态链接 | P |
| markdown | 1.0.0 | V | MIT | V:3947 | https://github.com/wooorm/markdown-rs | 纯 Rust 静态链接 | P |
| markup5ever | 0.12.1 | V | MIT OR Apache-2.0 | V:3957 | https://github.com/servo/html5ever | 纯 Rust 静态链接 | P |
| markup5ever_rcdom | 0.3.0 | V | MIT OR Apache-2.0 | V:3971 | https://github.com/servo/html5ever | 纯 Rust 静态链接 | P |
| maybe-rayon | 0.1.1 | V | MIT | V:3983 | https://github.com/shssoichiro/maybe-rayon | 纯 Rust 静态链接 | P |
| md-5 | 0.10.6 | V | MIT OR Apache-2.0 | V:3993 | https://github.com/RustCrypto/hashes | 纯 Rust 静态链接 | P |
| memchr | 2.8.3 | AV | Unlicense OR MIT | A:345 V:4003 | https://github.com/BurntSushi/memchr | 纯 Rust 静态链接 | PD |
| memmap2 | 0.9.12 | V | MIT OR Apache-2.0 | V:4009 | https://github.com/RazrFalcon/memmap2-rs | 纯 Rust 静态链接 | P |
| memoffset | 0.9.1 | V | MIT | V:4018 | https://github.com/Gilnaa/memoffset | 纯 Rust 静态链接 | P |
| metal | 0.29.0 | V | MIT OR Apache-2.0 | V:4027 | https://github.com/gfx-rs/metal-rs | 纯 Rust 静态链接 | P |
| mime | 0.3.18 | V | MIT OR Apache-2.0 | V:4042 | https://github.com/hyperium/mime | 纯 Rust 静态链接 | P |
| mime_guess | 2.0.5 | V | MIT | V:4048 | https://github.com/abonander/mime_guess | 纯 Rust 静态链接 | P |
| minimal-lexical | 0.2.1 | A | MIT/Apache-2.0 | A:351 | https://github.com/Alexhuszagh/minimal-lexical | 纯 Rust 静态链接 | P |
| miniz_oxide | 0.8.9 | V | MIT OR Zlib OR Apache-2.0 | V:4058 | https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide | 纯 Rust 静态链接 | P |
| miniz_oxide | 0.9.1 | V | MIT OR Zlib OR Apache-2.0 | V:4068 | https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide | 纯 Rust 静态链接 | P |
| mio | 1.2.5 | V | MIT | V:4078 | https://github.com/tokio-rs/mio | 纯 Rust 静态链接 | P |
| moxcms | 0.8.1 | V | BSD-3-Clause OR Apache-2.0 | V:4090 | https://github.com/awxkee/moxcms.git | 纯 Rust 静态链接 | P |
| multiversion | 0.8.1 | V | MIT OR Apache-2.0 | V:4100 | https://github.com/calebzulawski/multiversion | 纯 Rust 静态链接 | P |
| multiversion-macros | 0.8.1 | V | MIT OR Apache-2.0 | V:4110 | https://github.com/calebzulawski/multiversion | 纯 Rust 静态链接 | P |
| multiversion_no_op | 1.0.0 | V | Apache-2.0 OR MIT | V:4122 | https://github.com/hsivonen/multiversion_no_op | 纯 Rust 静态链接 | P |
| mutate_once | 0.1.2 | L | BSD-2-Clause | L:4355 | https://github.com/kamadak/mutate_once-rs | 纯 Rust 静态链接 | P |
| naga | 30.0.2 | V | MIT OR Apache-2.0 | V:4128 | https://github.com/gfx-rs/wgpu | 纯 Rust 静态链接 | P |
| naga-types | 30.0.2 | V | MIT OR Apache-2.0 | V:4154 | https://github.com/gfx-rs/wgpu | 纯 Rust 静态链接 | P |
| ndk-sys | 0.6.0+11769913 | V | MIT OR Apache-2.0 | V:4166 | https://github.com/rust-mobile/ndk | 纯 Rust 静态链接 | P |
| new_debug_unreachable | 1.0.6 | V | MIT | V:4175 | https://github.com/mbrubeck/rust-debug-unreachable | 纯 Rust 静态链接 | P |
| no_std_io2 | 0.9.4 | V | Apache-2.0 OR MIT | V:4181 | https://github.com/wcampbell0x2a/no-std-io2 | 纯 Rust 静态链接 | P |
| nohash-hasher | 0.2.0 | V | Apache-2.0 OR MIT | V:4190 | https://github.com/paritytech/nohash-hasher | 纯 Rust 静态链接 | P |
| nom | 7.1.3 | A | MIT | A:357 | https://github.com/Geal/nom | 纯 Rust 静态链接 | P |
| nom | 8.0.0 | V | MIT | V:4196 | https://github.com/rust-bakery/nom | 纯 Rust 静态链接 | P |
| noop_proc_macro | 0.3.0 | V | MIT | V:4205 | https://github.com/lu-zero/noop_proc_macro | 纯 Rust 静态链接 | P |
| normpath | 1.5.2 | V | MIT OR Apache-2.0 | V:4211 | https://github.com/dylni/normpath | 纯 Rust 静态链接 | P |
| notify | 8.2.2 | V | CC0-1.0 | V:4220 | https://github.com/notify-rs/notify.git | 纯 Rust 静态链接 | PD |
| notify-rust | 4.19.0 | V | MIT OR Apache-2.0 | V:4239 | https://github.com/hoodie/notify-rust | 纯 Rust 静态链接 | P |
| notify-types | 2.3.1 | V | MIT OR Apache-2.0 | V:4253 | https://github.com/notify-rs/notify.git | 纯 Rust 静态链接 | P |
| ntapi | 0.4.3 | V | Apache-2.0 OR MIT | V:4262 | https://github.com/MSxDOS/ntapi | 纯 Rust 静态链接 | P |
| num | 0.4.3 | V | MIT OR Apache-2.0 | V:4271 | https://github.com/rust-num/num | 纯 Rust 静态链接 | P |
| num-bigint | 0.4.8 | V | MIT OR Apache-2.0 | V:4285 | https://github.com/rust-num/num-bigint | 纯 Rust 静态链接 | P |
| num-bigint-dig | 0.9.1 | V | MIT/Apache-2.0 | V:4295 | https://github.com/dignifiedquire/num-bigint | 纯 Rust 静态链接 | P |
| num-complex | 0.4.6 | V | MIT OR Apache-2.0 | V:4312 | https://github.com/rust-num/num-complex | 纯 Rust 静态链接 | P |
| num-conv | 0.2.2 | V | MIT OR Apache-2.0 | V:4321 | https://github.com/jhpratt/num-conv | 纯 Rust 静态链接 | P |
| num-derive | 0.4.2 | V | MIT OR Apache-2.0 | V:4327 | https://github.com/rust-num/num-derive | 纯 Rust 静态链接 | P |
| num-integer | 0.1.47 | V | MIT OR Apache-2.0 | V:4338 | https://github.com/rust-num/num-integer | 纯 Rust 静态链接 | P |
| num-iter | 0.1.46 | V | MIT OR Apache-2.0 | V:4347 | https://github.com/rust-num/num-iter | 纯 Rust 静态链接 | P |
| num-rational | 0.4.2 | V | MIT OR Apache-2.0 | V:4357 | https://github.com/rust-num/num-rational | 纯 Rust 静态链接 | P |
| num-traits | 0.2.19 | V | MIT OR Apache-2.0 | V:4368 | https://github.com/rust-num/num-traits | 纯 Rust 静态链接 | P |
| num_cpus | 1.17.0 | V | MIT OR Apache-2.0 | V:4378 | https://github.com/seanmonstar/num_cpus | 纯 Rust 静态链接 | P |
| objc | 0.2.7 | V | MIT | V:4388 | http://github.com/SSheldon/rust-objc | 纯 Rust 静态链接 | P |
| objc-foundation | 0.1.1 | V | MIT | V:4398 | http://github.com/SSheldon/rust-objc-foundation | 纯 Rust 静态链接 | P |
| objc-sys | 0.3.5 | V | MIT | V:4409 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2 | 0.5.3 | V | MIT | V:4415 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2 | 0.6.5 | AV | MIT | A:367 V:4425 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-app-kit | 0.2.2 | V | MIT | V:4434 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-app-kit | 0.3.2 | V | Zlib OR Apache-2.0 OR MIT | V:4450 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-av-foundation | 0.3.2 | A | Zlib OR Apache-2.0 OR MIT | A:376 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-cloud-kit | 0.3.2 | V | Zlib OR Apache-2.0 OR MIT | V:4472 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-core-audio | 0.3.2 | A | Zlib OR Apache-2.0 OR MIT | A:386 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-core-audio-types | 0.3.2 | A | Zlib OR Apache-2.0 OR MIT | A:398 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-core-data | 0.2.2 | V | MIT | V:4483 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-core-data | 0.3.2 | V | Zlib OR Apache-2.0 OR MIT | V:4495 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-core-foundation | 0.3.2 | AV | Zlib OR Apache-2.0 OR MIT | A:408 V:4506 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-core-graphics | 0.3.2 | AV | Zlib OR Apache-2.0 OR MIT | A:421 V:4519 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-core-image | 0.2.2 | V | MIT | V:4535 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-core-image | 0.3.2 | AV | Zlib OR Apache-2.0 OR MIT | A:437 V:4547 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-core-media | 0.3.2 | A | Zlib OR Apache-2.0 OR MIT | A:453 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-core-ml | 0.3.2 | A | Zlib OR Apache-2.0 OR MIT | A:468 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-core-services | 0.3.2 | V | Zlib OR Apache-2.0 OR MIT | V:4557 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-core-text | 0.3.2 | V | Zlib OR Apache-2.0 OR MIT | V:4567 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-core-video | 0.3.2 | AV | Zlib OR Apache-2.0 OR MIT | A:478 V:4579 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-encode | 4.1.0 | AV | MIT | A:491 V:4593 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-foundation | 0.2.2 | V | MIT | V:4599 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-foundation | 0.3.2 | AV | MIT | A:497 V:4611 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-image-io | 0.3.2 | A | Zlib OR Apache-2.0 OR MIT | A:510 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-io-surface | 0.3.2 | AV | Zlib OR Apache-2.0 OR MIT | A:522 V:4624 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-metal | 0.2.2 | V | MIT | V:4635 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-metal | 0.3.2 | AV | Zlib OR Apache-2.0 OR MIT | A:533 V:4647 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-quartz-core | 0.2.2 | V | MIT | V:4660 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-quartz-core | 0.3.2 | V | Zlib OR Apache-2.0 OR MIT | V:4673 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-security | 0.3.2 | V | Zlib OR Apache-2.0 OR MIT | V:4690 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-ui-kit | 0.3.2 | V | Zlib OR Apache-2.0 OR MIT | V:4699 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-uniform-type-identifiers | 0.3.2 | V | Zlib OR Apache-2.0 OR MIT | V:4713 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-user-notifications | 0.3.2 | V | Zlib OR Apache-2.0 OR MIT | V:4723 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc2-vision | 0.3.2 | A | Zlib OR Apache-2.0 OR MIT | A:547 | https://github.com/madsmtm/objc2 | 纯 Rust 静态链接 | P |
| objc_exception | 0.1.2 | V | MIT | V:4735 | http://github.com/SSheldon/rust-objc-exception | 纯 Rust 静态链接 | P |
| objc_id | 0.1.1 | V | MIT | V:4744 | http://github.com/SSheldon/rust-objc-id | 纯 Rust 静态链接 | P |
| object | 0.40.0 | V | Apache-2.0 OR MIT | V:4753 | https://github.com/gimli-rs/object | 纯 Rust 静态链接 | P |
| once_cell | 1.21.4 | AV | MIT OR Apache-2.0 | A:566 V:4762 | https://github.com/matklad/once_cell | 纯 Rust 静态链接 | P |
| oo7 | 0.6.0 | V | MIT | V:4768 | https://github.com/linux-credentials/oo7 | 纯 Rust 静态链接 | P |
| open | 5.4.5 | V | MIT | V:4803 | https://github.com/Byron/open-rs | 纯 Rust 静态链接 | P |
| openssl-probe | 0.2.2 | V | MIT OR Apache-2.0 | V:4813 | https://github.com/rustls/openssl-probe | 纯 Rust 静态链接 | P |
| option-ext | 0.2.0 | V | MPL-2.0 | V:4819 | https://github.com/soc/option-ext.git | 纯 Rust 静态链接 | M |
| ordered-float | 5.5.1 | V | MIT | V:4825 | https://github.com/reem/rust-ordered-float | 纯 Rust 静态链接 | P |
| ordered-stream | 0.2.0 | V | MIT OR Apache-2.0 | V:4834 | https://github.com/danieldg/ordered-stream | 纯 Rust 静态链接 | P |
| parking | 2.2.1 | V | Apache-2.0 OR MIT | V:4844 | https://github.com/smol-rs/parking | 纯 Rust 静态链接 | P |
| parking_lot | 0.12.5 | V | MIT OR Apache-2.0 | V:4850 | https://github.com/Amanieu/parking_lot | 纯 Rust 静态链接 | P |
| parking_lot_core | 0.9.12 | V | MIT OR Apache-2.0 | V:4860 | https://github.com/Amanieu/parking_lot | 纯 Rust 静态链接 | P |
| paste | 1.0.15 | V | MIT OR Apache-2.0 | V:4873 | https://github.com/dtolnay/paste | 纯 Rust 静态链接 | P |
| pastey | 0.1.1 | V | MIT OR Apache-2.0 | V:4879 | https://github.com/as1100k/pastey | 纯 Rust 静态链接 | P |
| pathfinder_geometry | 0.5.1 | V | MIT/Apache-2.0 | V:4885 | https://github.com/servo/pathfinder | 纯 Rust 静态链接 | P |
| pathfinder_simd | 0.5.7 | V | MIT OR Apache-2.0 | V:4895 | https://github.com/servo/pathfinder | 纯 Rust 静态链接 | P |
| pbkdf2 | 0.12.2 | V | MIT OR Apache-2.0 | V:4904 | https://github.com/RustCrypto/password-hashes/tree/master/pbkdf2 | 纯 Rust 静态链接 | P |
| percent-encoding | 2.3.2 | AV | MIT OR Apache-2.0 | A:572 V:4914 | https://github.com/servo/rust-url/ | 纯 Rust 静态链接 | P |
| phf | 0.11.3 | V | MIT | V:4920 | https://github.com/rust-phf/rust-phf | 纯 Rust 静态链接 | P |
| phf | 0.13.1 | V | MIT | V:4929 | https://github.com/rust-phf/rust-phf | 纯 Rust 静态链接 | P |
| phf_codegen | 0.11.3 | V | MIT | V:4940 | https://github.com/rust-phf/rust-phf | 纯 Rust 静态链接 | P |
| phf_generator | 0.11.3 | V | MIT | V:4950 | https://github.com/rust-phf/rust-phf | 纯 Rust 静态链接 | P |
| phf_generator | 0.13.1 | V | MIT | V:4960 | https://github.com/rust-phf/rust-phf | 纯 Rust 静态链接 | P |
| phf_macros | 0.13.1 | V | MIT | V:4970 | https://github.com/rust-phf/rust-phf | 纯 Rust 静态链接 | P |
| phf_shared | 0.11.3 | V | MIT | V:4983 | https://github.com/rust-phf/rust-phf | 纯 Rust 静态链接 | P |
| phf_shared | 0.13.1 | V | MIT | V:4992 | https://github.com/rust-phf/rust-phf | 纯 Rust 静态链接 | P |
| pico-args | 0.5.0 | V | MIT | V:5001 | https://github.com/RazrFalcon/pico-args | 纯 Rust 静态链接 | P |
| pin-project | 1.2.0 | V | Apache-2.0 OR MIT | V:5007 | https://github.com/taiki-e/pin-project | 纯 Rust 静态链接 | P |
| pin-project-internal | 1.2.0 | V | Apache-2.0 OR MIT | V:5016 | https://github.com/taiki-e/pin-project | 纯 Rust 静态链接 | P |
| pin-project-lite | 0.2.18 | V | Apache-2.0 OR MIT | V:5027 | https://github.com/taiki-e/pin-project-lite | 纯 Rust 静态链接 | P |
| piper | 0.2.5 | V | MIT OR Apache-2.0 | V:5033 | https://github.com/smol-rs/piper | 纯 Rust 静态链接 | P |
| pkg-config | 0.3.34 | V | MIT OR Apache-2.0 | V:5044 | https://github.com/rust-lang/pkg-config-rs | 纯 Rust 静态链接 | P |
| plain | 0.2.3 | A | MIT/Apache-2.0 | A:578 | https://github.com/randomites/plain | 纯 Rust 静态链接 | P |
| png | 0.17.16 | V | MIT OR Apache-2.0 | V:5050 | https://github.com/image-rs/image-png | 纯 Rust 静态链接 | P |
| png | 0.18.1 | V | MIT OR Apache-2.0 | V:5063 | https://github.com/image-rs/image-png | 纯 Rust 静态链接 | P |
| polling | 3.11.0 | V | Apache-2.0 OR MIT | V:5076 | https://github.com/smol-rs/polling | 纯 Rust 静态链接 | P |
| pollster | 0.4.0 | V | Apache-2.0/MIT | V:5090 | https://github.com/zesterer/pollster | 纯 Rust 静态链接 | P |
| polycool | 0.4.0 | V | MIT OR Apache-2.0 | V:5096 | https://github.com/linebender/kurbo | 纯 Rust 静态链接 | P |
| portable-atomic | 1.15.0 | V | Apache-2.0 OR MIT | V:5105 | https://github.com/taiki-e/portable-atomic | 纯 Rust 静态链接 | P |
| portable-atomic-util | 0.2.8 | V | Apache-2.0 OR MIT | V:5111 | https://github.com/taiki-e/portable-atomic-util | 纯 Rust 静态链接 | P |
| potential_utf | 0.1.6 | V | Unicode-3.0 | V:5120 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| powerfmt | 0.2.1 | V | MIT OR Apache-2.0 | V:5131 | https://github.com/jhpratt/powerfmt | 纯 Rust 静态链接 | P |
| ppv-lite86 | 0.2.21 | V | MIT OR Apache-2.0 | V:5137 | https://github.com/cryptocorrosion/cryptocorrosion | 纯 Rust 静态链接 | P |
| precomputed-hash | 0.1.1 | V | MIT | V:5146 | https://github.com/emilio/precomputed-hash | 纯 Rust 静态链接 | P |
| presser | 0.3.1 | V | MIT OR Apache-2.0 | V:5152 | https://github.com/EmbarkStudios/presser | 纯 Rust 静态链接 | P |
| proc-macro-crate | 3.5.0 | V | MIT OR Apache-2.0 | V:5158 | https://github.com/bkchr/proc-macro-crate | 纯 Rust 静态链接 | P |
| proc-macro2 | 1.0.107 | AV | MIT OR Apache-2.0 | A:584 V:5167 | https://github.com/dtolnay/proc-macro2 | 纯 Rust 静态链接 | P |
| profiling | 1.0.18 | V | MIT OR Apache-2.0 | V:5176 | https://github.com/aclysma/profiling | 纯 Rust 静态链接 | P |
| profiling-procmacros | 1.0.18 | V | MIT OR Apache-2.0 | V:5185 | https://github.com/aclysma/profiling | 纯 Rust 静态链接 | P |
| pxfm | 0.1.30 | V | BSD-3-Clause OR Apache-2.0 | V:5195 | https://github.com/awxkee/pxfm | 纯 Rust 静态链接 | P |
| qoi | 0.4.1 | V | MIT/Apache-2.0 | V:5201 | https://github.com/aldanor/qoi-rust | 纯 Rust 静态链接 | P |
| quick-error | 2.0.1 | V | MIT/Apache-2.0 | V:5210 | http://github.com/tailhook/quick-error | 纯 Rust 静态链接 | P |
| quick-xml | 0.41.0 | V | MIT | V:5216 | https://github.com/tafia/quick-xml | 纯 Rust 静态链接 | P |
| quinn | 0.11.12 | V | MIT OR Apache-2.0 | V:5225 | https://github.com/quinn-rs/quinn | 纯 Rust 静态链接 | P |
| quinn-proto | 0.11.19 | V | MIT OR Apache-2.0 | V:5245 | https://github.com/quinn-rs/quinn | 纯 Rust 静态链接 | P |
| quinn-udp | 0.5.16 | V | MIT OR Apache-2.0 | V:5267 | https://github.com/quinn-rs/quinn | 纯 Rust 静态链接 | P |
| quote | 1.0.47 | AV | MIT OR Apache-2.0 | A:593 V:5281 | https://github.com/dtolnay/quote | 纯 Rust 静态链接 | P |
| r-efi | 5.3.0 | V | MIT OR Apache-2.0 OR LGPL-2.1-or-later | V:5290 | https://github.com/r-efi/r-efi | 纯 Rust 静态链接 | P |
| r-efi | 6.0.0 | AV | MIT OR Apache-2.0 OR LGPL-2.1-or-later | A:602 V:5296 | https://github.com/r-efi/r-efi | 纯 Rust 静态链接 | P |
| rand | 0.10.4 | V | MIT OR Apache-2.0 | V:5323 | https://github.com/rust-random/rand | 纯 Rust 静态链接 | P |
| rand | 0.8.8 | V | MIT OR Apache-2.0 | V:5302 | https://github.com/rust-random/rand | 纯 Rust 静态链接 | P |
| rand | 0.9.5 | V | MIT OR Apache-2.0 | V:5313 | https://github.com/rust-random/rand | 纯 Rust 静态链接 | P |
| rand_chacha | 0.3.1 | V | MIT OR Apache-2.0 | V:5334 | https://github.com/rust-random/rand | 纯 Rust 静态链接 | P |
| rand_chacha | 0.9.0 | V | MIT OR Apache-2.0 | V:5344 | https://github.com/rust-random/rand | 纯 Rust 静态链接 | P |
| rand_core | 0.10.1 | V | MIT OR Apache-2.0 | V:5372 | https://github.com/rust-random/rand_core | 纯 Rust 静态链接 | P |
| rand_core | 0.6.4 | V | MIT OR Apache-2.0 | V:5354 | https://github.com/rust-random/rand | 纯 Rust 静态链接 | P |
| rand_core | 0.9.5 | V | MIT OR Apache-2.0 | V:5363 | https://github.com/rust-random/rand | 纯 Rust 静态链接 | P |
| rand_pcg | 0.10.3 | V | MIT OR Apache-2.0 | V:5378 | https://github.com/rust-random/rngs | 纯 Rust 静态链接 | P |
| range-alloc | 0.1.5 | V | MIT OR Apache-2.0 | V:5387 | https://github.com/gfx-rs/range-alloc | 纯 Rust 静态链接 | P |
| rangemap | 1.9.0 | V | MIT/Apache-2.0 | V:5393 | https://github.com/jeffparsons/rangemap | 纯 Rust 静态链接 | P |
| rav1e | 0.8.1 | V | BSD-2-Clause | V:5399 | https://github.com/xiph/rav1e/ | 纯 Rust 静态链接 | P |
| ravif | 0.13.0 | V | BSD-3-Clause | V:5434 | https://github.com/kornelski/cavif-rs | 纯 Rust 静态链接 | P |
| raw-window-handle | 0.6.2 | V | MIT OR Apache-2.0 OR Zlib | V:5449 | https://github.com/rust-windowing/raw-window-handle | 纯 Rust 静态链接 | P |
| raw-window-metal | 1.1.0 | V | MIT OR Apache-2.0 | V:5455 | https://github.com/rust-windowing/raw-window-metal | 纯 Rust 静态链接 | P |
| rayon | 1.12.0 | V | MIT OR Apache-2.0 | V:5467 | https://github.com/rayon-rs/rayon | 纯 Rust 静态链接 | P |
| rayon-core | 1.13.0 | V | MIT OR Apache-2.0 | V:5477 | https://github.com/rayon-rs/rayon | 纯 Rust 静态链接 | P |
| read-fonts | 0.37.0 | V | MIT OR Apache-2.0 | V:5487 | https://github.com/googlefonts/fontations | 纯 Rust 静态链接 | P |
| read-fonts | 0.41.0 | V | MIT OR Apache-2.0 | V:5498 | https://github.com/googlefonts/fontations | 纯 Rust 静态链接 | P |
| redox_syscall | 0.5.18 | V | MIT | V:5509 | https://gitlab.redox-os.org/redox-os/syscall | 纯 Rust 静态链接 | P |
| redox_users | 0.4.6 | V | MIT | V:5518 | https://gitlab.redox-os.org/redox-os/users | 纯 Rust 静态链接 | P |
| redox_users | 0.5.3 | V | MIT | V:5529 | https://gitlab.redox-os.org/redox-os/users | 纯 Rust 静态链接 | P |
| ref-cast | 1.0.27 | V | MIT OR Apache-2.0 | V:5539 | https://github.com/dtolnay/ref-cast | 纯 Rust 静态链接 | P |
| ref-cast-impl | 1.0.27 | V | MIT OR Apache-2.0 | V:5548 | https://github.com/dtolnay/ref-cast | 纯 Rust 静态链接 | P |
| regex | 1.13.2 | V | MIT OR Apache-2.0 | V:5559 | https://github.com/rust-lang/regex | 纯 Rust 静态链接 | P |
| regex-automata | 0.4.19 | V | MIT OR Apache-2.0 | V:5571 | https://github.com/rust-lang/regex | 纯 Rust 静态链接 | P |
| regex-syntax | 0.8.12 | V | MIT OR Apache-2.0 | V:5582 | https://github.com/rust-lang/regex | 纯 Rust 静态链接 | P |
| renderdoc-sys | 1.1.0 | V | MIT OR Apache-2.0 | V:5588 | https://github.com/ebkalderon/renderdoc-rs | 纯 Rust 静态链接 | P |
| resvg | 0.45.1 | V | Apache-2.0 OR MIT | V:5594 | https://github.com/linebender/resvg | 纯 Rust 静态链接 | P |
| resvg | 0.46.0 | V | Apache-2.0 OR MIT | V:5611 | https://github.com/linebender/resvg | 纯 Rust 静态链接 | P |
| rgb | 0.8.53 | V | MIT | V:5628 | https://github.com/kornelski/rust-rgb | 纯 Rust 静态链接 | P |
| ring | 0.17.14 | V | Apache-2.0 AND ISC | V:5637 | https://github.com/briansmith/ring | 纯 Rust 静态链接 | P-isc |
| ropey | 2.0.0-beta.1 | V | MIT OR Apache-2.0 | V:5651 | https://github.com/cessen/ropey | 纯 Rust 静态链接 | P |
| roxmltree | 0.20.0 | V | MIT OR Apache-2.0 | V:5660 | https://github.com/RazrFalcon/roxmltree | 纯 Rust 静态链接 | P |
| roxmltree | 0.21.2 | V | MIT OR Apache-2.0 | V:5666 | https://github.com/RazrFalcon/roxmltree | 纯 Rust 静态链接 | P |
| rusqlite | 0.43.0 | L | MIT | L:5935 | https://github.com/rusqlite/rusqlite | 纯 Rust 静态链接 | P |
| rust-embed | 8.14.0 | V | MIT | V:5675 | https://pyrossh.dev/repos/rust-embed | 纯 Rust 静态链接 | P |
| rust-embed-impl | 8.14.0 | V | MIT | V:5686 | https://pyrossh.dev/repos/rust-embed | 纯 Rust 静态链接 | P |
| rust-embed-utils | 8.14.0 | V | MIT | V:5701 | https://pyrossh.dev/repos/rust-embed | 纯 Rust 静态链接 | P |
| rust-i18n | 4.2.4 | V | MIT | V:5712 | https://github.com/longbridge/rust-i18n | 纯 Rust 静态链接 | P |
| rust-i18n-macro | 4.2.4 | V | MIT | V:5725 | https://github.com/longbridge/rust-i18n | 纯 Rust 静态链接 | P |
| rust-i18n-support | 4.2.4 | V | MIT | V:5740 | https://github.com/longbridge/rust-i18n | 纯 Rust 静态链接 | P |
| rustc-demangle | 0.1.28 | V | MIT/Apache-2.0 | V:5760 | https://github.com/rust-lang/rustc-demangle | 纯 Rust 静态链接 | P |
| rustc-hash | 1.1.0 | V | Apache-2.0/MIT | V:5766 | https://github.com/rust-lang-nursery/rustc-hash | 纯 Rust 静态链接 | P |
| rustc-hash | 2.1.3 | AV | Apache-2.0 OR MIT | A:608 V:5772 | https://github.com/rust-lang/rustc-hash | 纯 Rust 静态链接 | P |
| rustc_version | 0.4.1 | V | MIT OR Apache-2.0 | V:5778 | https://github.com/djc/rustc-version-rs | 纯 Rust 静态链接 | P |
| rustix | 1.1.6 | AV | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | A:614 V:5787 | https://github.com/bytecodealliance/rustix | 纯 Rust 静态链接 | P |
| rustls | 0.23.46 | V | Apache-2.0 OR ISC OR MIT | V:5800 | https://github.com/rustls/rustls | 纯 Rust 静态链接 | P-isc |
| rustls-native-certs | 0.8.5 | V | Apache-2.0 OR ISC OR MIT | V:5814 | https://github.com/rustls/rustls-native-certs | 纯 Rust 静态链接 | P-isc |
| rustls-pemfile | 2.2.0 | V | Apache-2.0 OR ISC OR MIT | V:5826 | https://github.com/rustls/pemfile | 纯 Rust 静态链接 | P-isc |
| rustls-pki-types | 1.16.0 | V | MIT OR Apache-2.0 | V:5835 | https://github.com/rustls/pki-types | 纯 Rust 静态链接 | P |
| rustls-webpki | 0.103.17 | V | ISC | V:5845 | https://github.com/rustls/webpki | 纯 Rust 静态链接 | P-isc |
| rustversion | 1.0.23 | V | MIT OR Apache-2.0 | V:5856 | https://github.com/dtolnay/rustversion | 纯 Rust 静态链接 | P |
| rustybuzz | 0.20.1 | V | MIT | V:5862 | https://github.com/harfbuzz/rustybuzz | 纯 Rust 静态链接 | P |
| ryu | 1.0.23 | V | Apache-2.0 OR BSL-1.0 | V:5880 | https://github.com/dtolnay/ryu | 纯 Rust 静态链接 | P |
| same-file | 1.0.6 | V | Unlicense/MIT | V:5886 | https://github.com/BurntSushi/same-file | 纯 Rust 静态链接 | PD |
| schannel | 0.1.30 | V | MIT | V:5895 | https://github.com/steffengy/schannel-rs | 纯 Rust 静态链接 | P |
| schemars | 1.2.3 | V | MIT | V:5904 | https://github.com/GREsau/schemars | 纯 Rust 静态链接 | P |
| schemars_derive | 1.2.3 | V | MIT | V:5918 | https://github.com/GREsau/schemars | 纯 Rust 静态链接 | P |
| scoped-tls | 1.0.1 | V | MIT/Apache-2.0 | V:5930 | https://github.com/alexcrichton/scoped-tls | 纯 Rust 静态链接 | P |
| scopeguard | 1.2.0 | V | MIT OR Apache-2.0 | V:5936 | https://github.com/bluss/scopeguard | 纯 Rust 静态链接 | P |
| screencapturekit | 0.2.8 | V | MIT OR Apache-2.0 | V:5942 | https://github.com/svtlabs/screencapturekit-rs/tree/main/screencapturekit | 纯 Rust 静态链接 | P |
| screencapturekit-sys | 0.2.8 | V | MIT OR Apache-2.0 | V:5951 | https://github.com/svtlabs/screencapturekit-rs/tree/main/screencapturekit-sys | 纯 Rust 静态链接 | P |
| scroll | 0.12.0 | A | MIT | A:627 | https://github.com/m4b/scroll | 纯 Rust 静态链接 | P |
| scroll_derive | 0.12.1 | A | MIT | A:636 | https://github.com/m4b/scroll | 纯 Rust 静态链接 | P |
| seahash | 4.1.0 | V | MIT | V:5965 | https://gitlab.redox-os.org/redox-os/seahash | 纯 Rust 静态链接 | P |
| security-framework | 3.7.0 | V | MIT OR Apache-2.0 | V:5971 | https://github.com/kornelski/rust-security-framework | 纯 Rust 静态链接 | P |
| security-framework-sys | 2.17.0 | V | MIT OR Apache-2.0 | V:5984 | https://github.com/kornelski/rust-security-framework | 纯 Rust 静态链接 | P |
| self_cell | 1.3.0 | V | Apache-2.0 OR GPL-2.0-only | V:5994 | https://github.com/Voultapher/self_cell | 纯 Rust 静态链接 | E1 |
| semver | 1.0.28 | AV | MIT OR Apache-2.0 | A:647 V:6000 | https://github.com/dtolnay/semver | 纯 Rust 静态链接 | P |
| serde | 1.0.229 | AV | MIT OR Apache-2.0 | A:657 V:6010 | https://github.com/serde-rs/serde | 纯 Rust 静态链接 | P |
| serde-saphyr | 1.3.0 | V | MIT OR Apache-2.0 | V:6020 | https://github.com/bourumir-wyngs/serde-saphyr | 纯 Rust 静态链接 | P |
| serde_bytes | 0.11.19 | V | MIT OR Apache-2.0 | V:6037 | https://github.com/serde-rs/bytes | 纯 Rust 静态链接 | P |
| serde_core | 1.0.229 | AV | MIT OR Apache-2.0 | A:667 V:6047 | https://github.com/serde-rs/serde | 纯 Rust 静态链接 | P |
| serde_derive | 1.0.229 | AV | MIT OR Apache-2.0 | A:676 V:6056 | https://github.com/serde-rs/serde | 纯 Rust 静态链接 | P |
| serde_derive_internals | 0.30.0 | V | MIT OR Apache-2.0 | V:6067 | https://github.com/serde-rs/serde | 纯 Rust 静态链接 | P |
| serde_json | 1.0.154 | AV | MIT OR Apache-2.0 | A:687 V:6078 | https://github.com/serde-rs/json | 纯 Rust 静态链接 | P |
| serde_repr | 0.1.21 | V | MIT OR Apache-2.0 | V:6093 | https://github.com/dtolnay/serde-repr | 纯 Rust 静态链接 | P |
| serde_spanned | 0.6.9 | V | MIT OR Apache-2.0 | V:6104 | https://github.com/toml-rs/toml | 纯 Rust 静态链接 | P |
| serde_spanned | 1.1.3 | AV | MIT OR Apache-2.0 | A:700 V:6113 | https://github.com/toml-rs/toml | 纯 Rust 静态链接 | P |
| serde_urlencoded | 0.7.1 | V | MIT/Apache-2.0 | V:6122 | https://github.com/nox/serde_urlencoded | 纯 Rust 静态链接 | P |
| sha1_smol | 1.0.1 | V | BSD-3-Clause | V:6134 | https://github.com/mitsuhiko/sha1-smol | 纯 Rust 静态链接 | P |
| sha2 | 0.10.9 | V | MIT OR Apache-2.0 | V:6140 | https://github.com/RustCrypto/hashes | 纯 Rust 静态链接 | P |
| sha2 | 0.11.1 | V | MIT OR Apache-2.0 | V:6151 | https://github.com/RustCrypto/hashes | 纯 Rust 静态链接 | P |
| sha2 | 0.11.2 | L | MIT OR Apache-2.0 | L:6382 | https://github.com/RustCrypto/hashes | 纯 Rust 静态链接 | P |
| shellexpand | 3.1.2 | V | MIT/Apache-2.0 | V:6162 | https://gitlab.com/ijackson/rust-shellexpand | 纯 Rust 静态链接 | P |
| shlex | 2.0.1 | AV | MIT OR Apache-2.0 | A:709 V:6171 | https://github.com/comex/rust-shlex | 纯 Rust 静态链接 | P |
| signal-hook-registry | 1.4.8 | V | MIT OR Apache-2.0 | V:6177 | https://github.com/vorner/signal-hook | 纯 Rust 静态链接 | P |
| simd-adler32 | 0.3.10 | V | MIT | V:6187 | https://github.com/mcountryman/simd-adler32 | 纯 Rust 静态链接 | P |
| simd_helpers | 0.1.1 | V | MIT | V:6193 | https://github.com/lu-zero/simd_helpers | 纯 Rust 静态链接 | P |
| simdutf8 | 0.1.5 | V | MIT OR Apache-2.0 | V:6199 | https://github.com/rusticstuff/simdutf8 | 纯 Rust 静态链接 | P |
| similar | 2.7.0 | V | Apache-2.0 | V:6205 | https://github.com/mitsuhiko/similar | 纯 Rust 静态链接 | P |
| simplecss | 0.2.2 | V | Apache-2.0 OR MIT | V:6215 | https://github.com/linebender/simplecss | 纯 Rust 静态链接 | P |
| siphasher | 1.0.4 | AV | MIT OR Apache-2.0 | A:715 V:6224 | https://github.com/jedisct1/rust-siphash | 纯 Rust 静态链接 | P |
| skrifa | 0.40.0 | V | MIT OR Apache-2.0 | V:6230 | https://github.com/googlefonts/fontations | 纯 Rust 静态链接 | P |
| skrifa | 0.44.0 | V | MIT OR Apache-2.0 | V:6240 | https://github.com/googlefonts/fontations | 纯 Rust 静态链接 | P |
| slab | 0.4.12 | V | MIT | V:6250 | https://github.com/tokio-rs/slab | 纯 Rust 静态链接 | P |
| slotmap | 1.1.1 | V | Zlib | V:6256 | https://github.com/orlp/slotmap | 纯 Rust 静态链接 | P |
| smallvec | 1.16.6 | V | MIT OR Apache-2.0 | V:6265 | https://github.com/smallvec/smallvec | 纯 Rust 静态链接 | P |
| smawk | 0.3.3 | A | MIT | A:721 | https://github.com/mgeisler/smawk | 纯 Rust 静态链接 | P |
| smol | 2.0.2 | V | Apache-2.0 OR MIT | V:6271 | https://github.com/smol-rs/smol | 纯 Rust 静态链接 | P |
| smol_str | 0.3.7 | V | MIT OR Apache-2.0 | V:6288 | https://github.com/rust-lang/rust-analyzer/tree/master/lib/smol_str | 纯 Rust 静态链接 | P |
| socket2 | 0.6.5 | V | MIT OR Apache-2.0 | V:6297 | https://github.com/rust-lang/socket2 | 纯 Rust 静态链接 | P |
| spin | 0.10.1 | V | MIT | V:6316 | https://github.com/mvdnes/spin-rs.git | 纯 Rust 静态链接 | P |
| spin | 0.9.9 | V | MIT | V:6307 | https://github.com/mvdnes/spin-rs.git | 纯 Rust 静态链接 | P |
| spirv | 0.4.0+sdk-1.4.341.0 | V | Apache-2.0 | V:6325 | https://github.com/gfx-rs/rspirv | 纯 Rust 静态链接 | P |
| stable_deref_trait | 1.2.1 | V | MIT OR Apache-2.0 | V:6334 | https://github.com/storyyeller/stable_deref_trait | 纯 Rust 静态链接 | P |
| static_assertions | 1.1.0 | AV | MIT OR Apache-2.0 | A:727 V:6340 | https://github.com/nvzqz/static-assertions-rs | 纯 Rust 静态链接 | P |
| str_indices | 0.4.4 | V | MIT OR Apache-2.0 | V:6346 | https://github.com/cessen/str_indices | 纯 Rust 静态链接 | P |
| strict-num | 0.1.1 | V | MIT | V:6352 | https://github.com/RazrFalcon/strict-num | 纯 Rust 静态链接 | P |
| string_cache | 0.8.9 | V | MIT OR Apache-2.0 | V:6361 | https://github.com/servo/string-cache | 纯 Rust 静态链接 | P |
| string_cache_codegen | 0.5.4 | V | MIT OR Apache-2.0 | V:6374 | https://github.com/servo/string-cache | 纯 Rust 静态链接 | P |
| strsim | 0.11.1 | A | MIT | A:733 | https://github.com/rapidfuzz/strsim-rs | 纯 Rust 静态链接 | P |
| strum | 0.28.0 | V | MIT | V:6386 | https://github.com/Peternator7/strum | 纯 Rust 静态链接 | P |
| strum_macros | 0.28.0 | V | MIT | V:6395 | https://github.com/Peternator7/strum | 纯 Rust 静态链接 | P |
| subtle | 2.6.1 | V | BSD-3-Clause | V:6407 | https://github.com/dalek-cryptography/subtle | 纯 Rust 静态链接 | P |
| svg_fmt | 0.4.5 | V | MIT/Apache-2.0 | V:6413 | https://github.com/nical/rust_debug | 纯 Rust 静态链接 | P |
| svgtypes | 0.15.3 | V | Apache-2.0 OR MIT | V:6419 | https://github.com/linebender/svgtypes | 纯 Rust 静态链接 | P |
| svgtypes | 0.16.2 | V | Apache-2.0 OR MIT | V:6429 | https://github.com/linebender/svgtypes | 纯 Rust 静态链接 | P |
| swash | 0.2.10 | V | Apache-2.0 OR MIT | V:6439 | https://github.com/dfrg/swash | 纯 Rust 静态链接 | P |
| syn | 2.0.119 | AV | MIT OR Apache-2.0 | A:739 V:6450 | https://github.com/dtolnay/syn | 纯 Rust 静态链接 | P |
| syn | 3.0.10 | AV | MIT OR Apache-2.0 | A:750 V:6461 | https://github.com/dtolnay/syn | 纯 Rust 静态链接 | P |
| sync_wrapper | 1.0.2 | V | Apache-2.0 | V:6472 | https://github.com/Actyx/sync_wrapper | 纯 Rust 静态链接 | P |
| synstructure | 0.14.0 | V | MIT | V:6481 | https://github.com/mystor/synstructure | 纯 Rust 静态链接 | P |
| sys-locale | 0.3.2 | V | MIT OR Apache-2.0 | V:6492 | https://github.com/1Password/sys-locale | 纯 Rust 静态链接 | P |
| sysinfo | 0.31.4 | V | MIT | V:6501 | https://github.com/GuillaumeGomez/sysinfo | 纯 Rust 静态链接 | P |
| system-configuration | 0.6.1 | V | MIT OR Apache-2.0 | V:6515 | https://github.com/mullvad/system-configuration-rs | 纯 Rust 静态链接 | P |
| system-configuration-sys | 0.6.0 | V | MIT OR Apache-2.0 | V:6526 | https://github.com/mullvad/system-configuration-rs | 纯 Rust 静态链接 | P |
| taffy | 0.15.1 | V | MIT | V:6536 | https://github.com/DioxusLabs/taffy | 纯 Rust 静态链接 | P |
| tao-core-video-sys | 0.2.0 | V | MIT | V:6547 | (none) | 纯 Rust 静态链接 | P |
| target-features | 0.1.6 | V | MIT OR Apache-2.0 | V:6559 | https://github.com/calebzulawski/target-features | 纯 Rust 静态链接 | P |
| tauri-winrt-notification | 0.8.1 | V | MIT OR Apache-2.0 | V:6565 | https://github.com/tauri-apps/winrt-notification | 纯 Rust 静态链接 | P |
| tempfile | 3.27.0 | AV | MIT OR Apache-2.0 | A:761 V:6576 | https://github.com/Stebalien/tempfile | 纯 Rust 静态链接 | P |
| tendril | 0.4.3 | V | MIT/Apache-2.0 | V:6589 | https://github.com/servo/tendril | 纯 Rust 静态链接 | P |
| termcolor | 1.4.1 | V | Unlicense OR MIT | V:6600 | https://github.com/BurntSushi/termcolor | 纯 Rust 静态链接 | PD |
| textwrap | 0.16.4 | A | MIT | A:774 | https://github.com/mgeisler/textwrap | 纯 Rust 静态链接 | P |
| thiserror | 1.0.69 | V | MIT OR Apache-2.0 | V:6609 | https://github.com/dtolnay/thiserror | 纯 Rust 静态链接 | P |
| thiserror | 2.0.21 | AV | MIT OR Apache-2.0 | A:784 V:6618 | https://github.com/dtolnay/thiserror | 纯 Rust 静态链接 | P |
| thiserror-impl | 1.0.69 | V | MIT OR Apache-2.0 | V:6627 | https://github.com/dtolnay/thiserror | 纯 Rust 静态链接 | P |
| thiserror-impl | 2.0.21 | AV | MIT OR Apache-2.0 | A:793 V:6638 | https://github.com/dtolnay/thiserror | 纯 Rust 静态链接 | P |
| tiff | 0.11.3 | V | MIT | V:6649 | https://github.com/image-rs/image-tiff | 纯 Rust 静态链接 | P |
| time | 0.3.55 | V | MIT OR Apache-2.0 | V:6663 | https://github.com/time-rs/time | 纯 Rust 静态链接 | P |
| time-core | 0.1.9 | V | MIT OR Apache-2.0 | V:6676 | https://github.com/time-rs/time | 纯 Rust 静态链接 | P |
| tiny-keccak | 2.0.2 | V | CC0-1.0 | V:6682 | (none) | 纯 Rust 静态链接 | PD |
| tiny-skia | 0.11.4 | V | BSD-3-Clause | V:6691 | https://github.com/RazrFalcon/tiny-skia | 纯 Rust 静态链接 | P |
| tiny-skia-path | 0.11.4 | V | BSD-3-Clause | V:6706 | https://github.com/RazrFalcon/tiny-skia/tree/master/path | 纯 Rust 静态链接 | P |
| tinystr | 0.8.5 | V | Unicode-3.0 | V:6717 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| tinyvec | 1.13.3 | V | Zlib OR Apache-2.0 OR MIT | V:6728 | https://github.com/Lokathor/tinyvec | 纯 Rust 静态链接 | P |
| tokio | 1.54.1 | V | MIT | V:6734 | https://github.com/tokio-rs/tokio | 纯 Rust 静态链接 | P |
| tokio-rustls | 0.26.6 | V | MIT OR Apache-2.0 | V:6748 | https://github.com/rustls/tokio-rustls | 纯 Rust 静态链接 | P |
| tokio-socks | 0.5.3 | V | MIT | V:6758 | https://github.com/sticnarf/tokio-socks | 纯 Rust 静态链接 | P |
| tokio-util | 0.7.20 | V | MIT | V:6770 | https://github.com/tokio-rs/tokio | 纯 Rust 静态链接 | P |
| toml | 0.8.23 | V | MIT OR Apache-2.0 | V:6784 | https://github.com/toml-rs/toml | 纯 Rust 静态链接 | P |
| toml | 1.2.3+spec-1.1.0 | AV | MIT OR Apache-2.0 | A:804 V:6796 | https://github.com/toml-rs/toml | 纯 Rust 静态链接 | P |
| toml_datetime | 0.6.11 | V | MIT OR Apache-2.0 | V:6811 | https://github.com/toml-rs/toml | 纯 Rust 静态链接 | P |
| toml_datetime | 1.1.3+spec-1.1.0 | AV | MIT OR Apache-2.0 | A:819 V:6820 | https://github.com/toml-rs/toml | 纯 Rust 静态链接 | P |
| toml_edit | 0.22.27 | V | MIT OR Apache-2.0 | V:6829 | https://github.com/toml-rs/toml | 纯 Rust 静态链接 | P |
| toml_edit | 0.25.21+spec-1.1.0 | V | MIT OR Apache-2.0 | V:6843 | https://github.com/toml-rs/toml | 纯 Rust 静态链接 | P |
| toml_parser | 1.1.7+spec-1.1.0 | AV | MIT OR Apache-2.0 | A:828 V:6855 | https://github.com/toml-rs/toml | 纯 Rust 静态链接 | P |
| toml_write | 0.1.2 | V | MIT OR Apache-2.0 | V:6864 | https://github.com/toml-rs/toml | 纯 Rust 静态链接 | P |
| toml_writer | 1.2.0+spec-1.1.0 | AV | MIT OR Apache-2.0 | A:837 V:6870 | https://github.com/toml-rs/toml | 纯 Rust 静态链接 | P |
| tower | 0.5.3 | V | MIT | V:6876 | https://github.com/tower-rs/tower | 纯 Rust 静态链接 | P |
| tower-layer | 0.3.3 | V | MIT | V:6891 | https://github.com/tower-rs/tower | 纯 Rust 静态链接 | P |
| tower-service | 0.3.3 | V | MIT | V:6897 | https://github.com/tower-rs/tower | 纯 Rust 静态链接 | P |
| tracing | 0.1.44 | V | MIT | V:6903 | https://github.com/tokio-rs/tracing | 纯 Rust 静态链接 | P |
| tracing-attributes | 0.1.31 | V | MIT | V:6915 | https://github.com/tokio-rs/tracing | 纯 Rust 静态链接 | P |
| tracing-core | 0.1.36 | V | MIT | V:6926 | https://github.com/tokio-rs/tracing | 纯 Rust 静态链接 | P |
| triomphe | 0.1.17 | V | MIT OR Apache-2.0 | V:6935 | https://github.com/Manishearth/triomphe | 纯 Rust 静态链接 | P |
| try-lock | 0.2.5 | V | MIT | V:6946 | https://github.com/seanmonstar/try-lock | 纯 Rust 静态链接 | P |
| ttf-parser | 0.25.1 | V | MIT OR Apache-2.0 | V:6952 | https://github.com/harfbuzz/ttf-parser | 纯 Rust 静态链接 | P |
| typenum | 1.20.1 | V | MIT OR Apache-2.0 | V:6961 | https://github.com/paholg/typenum | 纯 Rust 静态链接 | P |
| uds_windows | 1.2.1 | V | MIT | V:6967 | https://github.com/haraldh/rust_uds_windows | 纯 Rust 静态链接 | P |
| unicase | 2.10.0 | V | MIT OR Apache-2.0 | V:6978 | https://github.com/seanmonstar/unicase | 纯 Rust 静态链接 | P |
| unicode-bidi | 0.3.18 | V | MIT OR Apache-2.0 | V:6984 | https://github.com/servo/unicode-bidi | 纯 Rust 静态链接 | P |
| unicode-bidi-mirroring | 0.4.0 | V | MIT/Apache-2.0 | V:6990 | https://github.com/RazrFalcon/unicode-bidi-mirroring | 纯 Rust 静态链接 | P |
| unicode-ccc | 0.4.0 | V | MIT/Apache-2.0 | V:6996 | https://github.com/RazrFalcon/unicode-ccc | 纯 Rust 静态链接 | P |
| unicode-id | 0.3.7 | V | MIT OR Apache-2.0 | V:7002 | https://github.com/Boshen/unicode-id | 纯 Rust 静态链接 | P |
| unicode-ident | 1.0.27 | AV | (MIT OR Apache-2.0) AND Unicode-3.0 | A:843 V:7008 | https://github.com/dtolnay/unicode-ident | 纯 Rust 静态链接 | U |
| unicode-linebreak | 0.1.5 | V | Apache-2.0 | V:7014 | https://github.com/axelf4/unicode-linebreak | 纯 Rust 静态链接 | P |
| unicode-properties | 0.1.5 | V | (MIT OR Apache-2.0) AND Unicode-3.0 | V:7020 | https://github.com/unicode-rs/unicode-properties | 纯 Rust 静态链接 | U |
| unicode-script | 0.5.9 | V | MIT OR Apache-2.0 | V:7026 | https://github.com/unicode-rs/unicode-script | 纯 Rust 静态链接 | P |
| unicode-segmentation | 1.13.3 | V | MIT OR Apache-2.0 | V:7032 | https://github.com/unicode-rs/unicode-segmentation | 纯 Rust 静态链接 | P |
| unicode-vo | 0.1.0 | V | MIT/Apache-2.0 | V:7038 | https://github.com/RazrFalcon/unicode-vo | 纯 Rust 静态链接 | P |
| unicode-width | 0.2.3 | AV | MIT OR Apache-2.0 | A:849 V:7044 | https://github.com/unicode-rs/unicode-width | 纯 Rust 静态链接 | P |
| uniffi | 0.32.2 | A | MPL-2.0 | A:855 | https://github.com/mozilla/uniffi-rs | 纯 Rust 静态链接 | M |
| uniffi_bindgen | 0.32.2 | A | MPL-2.0 | A:871 | https://github.com/mozilla/uniffi-rs | 纯 Rust 静态链接 | M |
| uniffi_core | 0.32.2 | A | MPL-2.0 | A:897 | https://github.com/mozilla/uniffi-rs | 纯 Rust 静态链接 | M |
| uniffi_internal_macros | 0.32.2 | A | MPL-2.0 | A:909 | https://github.com/mozilla/uniffi-rs | 纯 Rust 静态链接 | M |
| uniffi_macros | 0.32.2 | A | MPL-2.0 | A:922 | https://github.com/mozilla/uniffi-rs | 纯 Rust 静态链接 | M |
| uniffi_meta | 0.32.2 | A | MPL-2.0 | A:939 | https://github.com/mozilla/uniffi-rs | 纯 Rust 静态链接 | M |
| uniffi_pipeline | 0.32.2 | A | MPL-2.0 | A:951 | https://github.com/mozilla/uniffi-rs | 纯 Rust 静态链接 | M |
| uniffi_udl | 0.32.2 | A | MPL-2.0 | A:964 | https://github.com/mozilla/uniffi-rs | 纯 Rust 静态链接 | M |
| untrusted | 0.9.0 | V | ISC | V:7050 | https://github.com/briansmith/untrusted | 纯 Rust 静态链接 | P-isc |
| url | 2.5.9 | V | MIT OR Apache-2.0 | V:7056 | https://github.com/servo/rust-url | 纯 Rust 静态链接 | P |
| usvg | 0.45.1 | V | Apache-2.0 OR MIT | V:7068 | https://github.com/linebender/resvg | 纯 Rust 静态链接 | P |
| usvg | 0.46.0 | V | Apache-2.0 OR MIT | V:7095 | https://github.com/linebender/resvg | 纯 Rust 静态链接 | P |
| utf-8 | 0.7.6 | V | MIT OR Apache-2.0 | V:7122 | https://github.com/SimonSapin/rust-utf8 | 纯 Rust 静态链接 | P |
| utf8_iter | 1.1.0 | V | Apache-2.0 OR MIT | V:7128 | https://github.com/hsivonen/utf8_iter | 纯 Rust 静态链接 | P |
| utf_types | 1.0.0 | V | Apache-2.0 OR MIT | V:7137 | https://github.com/hsivonen/utf_types | 纯 Rust 静态链接 | P |
| uuid | 1.29.3 | V | Apache-2.0 OR MIT | V:7143 | https://github.com/uuid-rs/uuid | 纯 Rust 静态链接 | P |
| v_frame | 0.3.9 | V | BSD-2-Clause | V:7156 | https://github.com/rust-av/v_frame | 纯 Rust 静态链接 | P |
| vcpkg | 0.2.15 | L | MIT/Apache-2.0 | L:7440 | https://github.com/mcgoo/vcpkg-rs | 纯 Rust 静态链接（构建期依赖） | P |
| version_check | 0.9.5 | V | MIT/Apache-2.0 | V:7167 | https://github.com/SergioBenitez/version_check | 纯 Rust 静态链接 | P |
| vswhom | 0.1.0 | V | MIT | V:7173 | https://github.com/nabijaczleweli/vswhom.rs | 纯 Rust 静态链接 | P |
| vswhom-sys | 0.1.3 | V | MIT | V:7183 | https://github.com/nabijaczleweli/vswhom-sys.rs | 纯 Rust 静态链接 | P |
| waker-fn | 1.2.0 | V | Apache-2.0 OR MIT | V:7193 | https://github.com/smol-rs/waker-fn | 纯 Rust 静态链接 | P |
| walkdir | 2.5.1 | V | Unlicense/MIT | V:7199 | https://github.com/BurntSushi/walkdir | 纯 Rust 静态链接 | PD |
| want | 0.3.2 | V | MIT | V:7209 | https://github.com/seanmonstar/want | 纯 Rust 静态链接 | P |
| wasi | 0.11.1+wasi-snapshot-preview1 | V | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | V:7218 | https://github.com/bytecodealliance/wasi | 纯 Rust 静态链接 | P |
| wasip2 | 1.0.4+wasi-0.2.12 | V | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | V:7224 | https://github.com/bytecodealliance/wasi-rs | 纯 Rust 静态链接 | P |
| wasm-bindgen | 0.2.130 | V | MIT OR Apache-2.0 | V:7233 | https://github.com/wasm-bindgen/wasm-bindgen | 纯 Rust 静态链接 | P |
| wasm-bindgen-futures | 0.4.80 | V | MIT OR Apache-2.0 | V:7245 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/futures | 纯 Rust 静态链接 | P |
| wasm-bindgen-macro | 0.2.130 | V | MIT OR Apache-2.0 | V:7256 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/macro | 纯 Rust 静态链接 | P |
| wasm-bindgen-macro-support | 0.2.130 | V | MIT OR Apache-2.0 | V:7266 | https://github.com/wasm-bindgen/wasm-bindgen/tree/main/crates/macro-support | 纯 Rust 静态链接 | P |
| wasm-bindgen-shared | 0.2.130 | V | MIT OR Apache-2.0 | V:7279 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/shared | 纯 Rust 静态链接 | P |
| wasm-streams | 0.4.2 | V | MIT OR Apache-2.0 | V:7288 | https://github.com/MattiasBuelens/wasm-streams/ | 纯 Rust 静态链接 | P |
| wasm_thread | 0.3.3 | V | Apache-2.0 OR MIT | V:7301 | https://github.com/chemicstry/wasm_thread | 纯 Rust 静态链接 | P |
| wayland-backend | 0.3.17 | V | MIT | V:7313 | https://github.com/smithay/wayland-rs | 纯 Rust 静态链接 | P |
| wayland-client | 0.31.15 | V | MIT | V:7328 | https://github.com/smithay/wayland-rs | 纯 Rust 静态链接 | P |
| wayland-cursor | 0.31.14 | V | MIT | V:7340 | https://github.com/smithay/wayland-rs | 纯 Rust 静态链接 | P |
| wayland-protocols | 0.32.13 | V | MIT | V:7351 | https://github.com/smithay/wayland-rs | 纯 Rust 静态链接 | P |
| wayland-protocols-plasma | 0.3.12 | V | MIT | V:7363 | https://github.com/smithay/wayland-rs | 纯 Rust 静态链接 | P |
| wayland-protocols-wlr | 0.3.12 | V | MIT | V:7376 | https://github.com/smithay/wayland-rs | 纯 Rust 静态链接 | P |
| wayland-scanner | 0.31.11 | V | MIT | V:7389 | https://github.com/smithay/wayland-rs | 纯 Rust 静态链接 | P |
| wayland-sys | 0.31.11 | V | MIT | V:7400 | https://github.com/smithay/wayland-rs | 纯 Rust 静态链接 | P |
| web-sys | 0.3.107 | V | MIT OR Apache-2.0 | V:7412 | https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/web-sys | 纯 Rust 静态链接 | P |
| web-time | 1.1.0 | V | MIT OR Apache-2.0 | V:7422 | https://github.com/daxpedda/web-time | 纯 Rust 静态链接 | P |
| weedle2 | 5.0.0 | A | MIT | A:976 | https://github.com/mozilla/uniffi-rs | 纯 Rust 静态链接 | P |
| weezl | 0.1.12 | V | MIT OR Apache-2.0 | V:7432 | https://github.com/image-rs/weezl | 纯 Rust 静态链接 | P |
| wgpu | 30.0.1 | V | MIT OR Apache-2.0 | V:7438 | https://github.com/gfx-rs/wgpu | 纯 Rust 静态链接 | P |
| wgpu-core | 30.0.2 | V | MIT OR Apache-2.0 | V:7468 | https://github.com/gfx-rs/wgpu | 纯 Rust 静态链接 | P |
| wgpu-core-deps-apple | 30.0.2 | V | MIT OR Apache-2.0 | V:7503 | https://github.com/gfx-rs/wgpu | 纯 Rust 静态链接 | P |
| wgpu-core-deps-emscripten | 30.0.2 | V | MIT OR Apache-2.0 | V:7512 | https://github.com/gfx-rs/wgpu | 纯 Rust 静态链接 | P |
| wgpu-core-deps-wasm | 30.0.2 | V | MIT OR Apache-2.0 | V:7521 | https://github.com/gfx-rs/wgpu | 纯 Rust 静态链接 | P |
| wgpu-core-deps-windows-linux-android | 30.0.2 | V | MIT OR Apache-2.0 | V:7530 | https://github.com/gfx-rs/wgpu | 纯 Rust 静态链接 | P |
| wgpu-hal | 30.0.2 | V | MIT OR Apache-2.0 | V:7539 | https://github.com/gfx-rs/wgpu | 纯 Rust 静态链接 | P |
| wgpu-naga-bridge | 30.0.2 | V | MIT OR Apache-2.0 | V:7595 | https://github.com/gfx-rs/wgpu | 纯 Rust 静态链接 | P |
| wgpu-types | 30.0.2 | V | MIT OR Apache-2.0 | V:7605 | https://github.com/gfx-rs/wgpu | 纯 Rust 静态链接 | P |
| which | 8.0.6 | V | MIT | V:7621 | https://github.com/harryfei/which-rs.git | 纯 Rust 静态链接 | P |
| winapi | 0.3.9 | V | MIT/Apache-2.0 | V:7630 | https://github.com/retep998/winapi-rs | 纯 Rust 静态链接 | P |
| winapi-i686-pc-windows-gnu | 0.4.0 | V | MIT/Apache-2.0 | V:7640 | https://github.com/retep998/winapi-rs | 纯 Rust 静态链接 | P |
| winapi-util | 0.1.11 | V | Unlicense OR MIT | V:7646 | https://github.com/BurntSushi/winapi-util | 纯 Rust 静态链接 | PD |
| winapi-x86_64-pc-windows-gnu | 0.4.0 | V | MIT/Apache-2.0 | V:7655 | https://github.com/retep998/winapi-rs | 纯 Rust 静态链接 | P |
| windows | 0.57.0 | V | MIT OR Apache-2.0 | V:7661 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows | 0.58.0 | V | MIT OR Apache-2.0 | V:7671 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows | 0.61.3 | V | MIT OR Apache-2.0 | V:7681 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows | 0.62.2 | V | MIT OR Apache-2.0 | V:7694 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-capture | 1.5.0 | V | MIT | V:7706 | https://github.com/NiiightmareXD/windows-capture | 纯 Rust 静态链接 | P |
| windows-collections | 0.2.0 | V | MIT OR Apache-2.0 | V:7719 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-collections | 0.3.2 | V | MIT OR Apache-2.0 | V:7728 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-core | 0.57.0 | V | MIT OR Apache-2.0 | V:7737 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-core | 0.58.0 | V | MIT OR Apache-2.0 | V:7749 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-core | 0.61.2 | V | MIT OR Apache-2.0 | V:7762 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-core | 0.62.2 | V | MIT OR Apache-2.0 | V:7775 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-future | 0.2.1 | V | MIT OR Apache-2.0 | V:7788 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-future | 0.3.2 | V | MIT OR Apache-2.0 | V:7799 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-implement | 0.57.0 | V | MIT OR Apache-2.0 | V:7810 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-implement | 0.58.0 | V | MIT OR Apache-2.0 | V:7821 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-implement | 0.60.2 | V | MIT OR Apache-2.0 | V:7832 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-interface | 0.57.0 | V | MIT OR Apache-2.0 | V:7843 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-interface | 0.58.0 | V | MIT OR Apache-2.0 | V:7854 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-interface | 0.59.3 | V | MIT OR Apache-2.0 | V:7865 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-link | 0.1.3 | V | MIT OR Apache-2.0 | V:7876 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-link | 0.2.1 | AV | MIT OR Apache-2.0 | A:985 V:7882 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-numerics | 0.2.0 | V | MIT OR Apache-2.0 | V:7888 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-numerics | 0.3.1 | V | MIT OR Apache-2.0 | V:7898 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-registry | 0.4.0 | V | MIT OR Apache-2.0 | V:7908 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-registry | 0.6.1 | V | MIT OR Apache-2.0 | V:7919 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-result | 0.1.2 | V | MIT OR Apache-2.0 | V:7930 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-result | 0.2.0 | V | MIT OR Apache-2.0 | V:7939 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-result | 0.3.4 | V | MIT OR Apache-2.0 | V:7948 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-result | 0.4.1 | V | MIT OR Apache-2.0 | V:7957 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-strings | 0.1.0 | V | MIT OR Apache-2.0 | V:7966 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-strings | 0.3.1 | V | MIT OR Apache-2.0 | V:7976 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-strings | 0.4.2 | V | MIT OR Apache-2.0 | V:7985 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-strings | 0.5.1 | V | MIT OR Apache-2.0 | V:7994 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-sys | 0.48.0 | V | MIT OR Apache-2.0 | V:8003 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-sys | 0.52.0 | V | MIT OR Apache-2.0 | V:8012 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-sys | 0.61.2 | AV | MIT OR Apache-2.0 | A:991 V:8021 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-targets | 0.48.5 | V | MIT OR Apache-2.0 | V:8030 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-targets | 0.52.6 | V | MIT OR Apache-2.0 | V:8045 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-targets | 0.53.5 | V | MIT OR Apache-2.0 | V:8061 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-threading | 0.1.0 | V | MIT OR Apache-2.0 | V:8078 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-threading | 0.2.1 | V | MIT OR Apache-2.0 | V:8087 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows-version | 0.1.7 | V | MIT OR Apache-2.0 | V:8096 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_aarch64_gnullvm | 0.48.5 | V | MIT OR Apache-2.0 | V:8105 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_aarch64_gnullvm | 0.52.6 | V | MIT OR Apache-2.0 | V:8111 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_aarch64_gnullvm | 0.53.1 | V | MIT OR Apache-2.0 | V:8117 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_aarch64_msvc | 0.48.5 | V | MIT OR Apache-2.0 | V:8123 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_aarch64_msvc | 0.52.6 | V | MIT OR Apache-2.0 | V:8129 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_aarch64_msvc | 0.53.1 | V | MIT OR Apache-2.0 | V:8135 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_i686_gnu | 0.48.5 | V | MIT OR Apache-2.0 | V:8141 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_i686_gnu | 0.52.6 | V | MIT OR Apache-2.0 | V:8147 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_i686_gnu | 0.53.1 | V | MIT OR Apache-2.0 | V:8153 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_i686_gnullvm | 0.52.6 | V | MIT OR Apache-2.0 | V:8159 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_i686_gnullvm | 0.53.1 | V | MIT OR Apache-2.0 | V:8165 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_i686_msvc | 0.48.5 | V | MIT OR Apache-2.0 | V:8171 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_i686_msvc | 0.52.6 | V | MIT OR Apache-2.0 | V:8177 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_i686_msvc | 0.53.1 | V | MIT OR Apache-2.0 | V:8183 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_x86_64_gnu | 0.48.5 | V | MIT OR Apache-2.0 | V:8189 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_x86_64_gnu | 0.52.6 | V | MIT OR Apache-2.0 | V:8195 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_x86_64_gnu | 0.53.1 | V | MIT OR Apache-2.0 | V:8201 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_x86_64_gnullvm | 0.48.5 | V | MIT OR Apache-2.0 | V:8207 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_x86_64_gnullvm | 0.52.6 | V | MIT OR Apache-2.0 | V:8213 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_x86_64_gnullvm | 0.53.1 | V | MIT OR Apache-2.0 | V:8219 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_x86_64_msvc | 0.48.5 | V | MIT OR Apache-2.0 | V:8225 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_x86_64_msvc | 0.52.6 | V | MIT OR Apache-2.0 | V:8231 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| windows_x86_64_msvc | 0.53.1 | V | MIT OR Apache-2.0 | V:8237 | https://github.com/microsoft/windows-rs | 纯 Rust 静态链接 | P |
| winnow | 0.7.15 | V | MIT | V:8243 | https://github.com/winnow-rs/winnow | 纯 Rust 静态链接 | P |
| winnow | 1.0.5 | AV | MIT | A:1000 V:8252 | https://github.com/winnow-rs/winnow | 纯 Rust 静态链接 | P |
| winreg | 0.56.0 | V | MIT | V:8261 | https://github.com/gentoo90/winreg-rs | 纯 Rust 静态链接 | P |
| wio | 0.2.2 | V | MIT/Apache-2.0 | V:8271 | https://github.com/retep998/wio-rs | 纯 Rust 静态链接 | P |
| wit-bindgen | 0.57.1 | V | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | V:8280 | https://github.com/bytecodealliance/wit-bindgen | 纯 Rust 静态链接 | P |
| writeable | 0.6.4 | V | Unicode-3.0 | V:8286 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| x11 | 2.21.0 | V | MIT | V:8292 | https://github.com/AltF02/x11-rs.git | 纯 Rust 静态链接 | P |
| x11rb | 0.13.2 | V | MIT OR Apache-2.0 | V:8302 | https://github.com/psychon/x11rb | 纯 Rust 静态链接 | P |
| x11rb-protocol | 0.13.2 | V | MIT OR Apache-2.0 | V:8316 | https://github.com/psychon/x11rb | 纯 Rust 静态链接 | P |
| xcb | 1.7.1 | V | MIT | V:8322 | https://github.com/rust-x-bindings/rust-xcb | 纯 Rust 静态链接 | P |
| xcursor | 0.3.11 | V | MIT | V:8334 | https://github.com/esposm03/xcursor-rs | 纯 Rust 静态链接 | P |
| xim-ctext | 0.3.0 | V | MIT | V:8340 | https://github.com/Riey/xim-rs | 纯 Rust 静态链接 | P |
| xim-parser | 0.2.2 | V | MIT | V:8349 | https://github.com/Riey/xim-rs | 纯 Rust 静态链接 | P |
| xkbcommon | 0.8.0 | V | MIT | V:8358 | https://github.com/rust-x-bindings/xkbcommon-rs | 纯 Rust 静态链接 | P |
| xkeysym | 0.2.1 | V | MIT OR Apache-2.0 OR Zlib | V:8370 | https://github.com/notgull/xkeysym | 纯 Rust 静态链接 | P |
| xml-rs | 0.8.29 | V | MIT | V:8376 | https://github.com/kornelski/xml-rs | 纯 Rust 静态链接 | P |
| xml5ever | 0.18.1 | V | MIT OR Apache-2.0 | V:8382 | https://github.com/servo/html5ever | 纯 Rust 静态链接 | P |
| xmlwriter | 0.1.0 | V | MIT | V:8393 | https://github.com/RazrFalcon/xmlwriter | 纯 Rust 静态链接 | P |
| y4m | 0.8.0 | V | MIT | V:8399 | https://github.com/image-rs/y4m.git | 纯 Rust 静态链接 | P |
| yazi | 0.2.2 | V | Apache-2.0 OR MIT | V:8405 | https://github.com/dfrg/yazi | 纯 Rust 静态链接 | P |
| yeslogic-fontconfig-sys | 6.0.1 | V | MIT | V:8411 | https://github.com/yeslogic/fontconfig-rs | 纯 Rust 静态链接 | P |
| yoke | 0.8.4 | V | Unicode-3.0 | V:8422 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| yoke-derive | 0.8.4 | V | Unicode-3.0 | V:8433 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| zbus | 5.19.0 | V | MIT | V:8445 | https://github.com/z-galaxy/zbus/ | 纯 Rust 静态链接 | P |
| zbus | 6.5.0 | V | MIT | V:8480 | https://github.com/z-galaxy/zbus/ | 纯 Rust 静态链接 | P |
| zbus-lockstep | 0.5.2 | V | MIT | V:8507 | https://github.com/luukvanderduim/zbus-lockstep | 纯 Rust 静态链接 | P |
| zbus-lockstep-macros | 0.5.2 | V | MIT | V:8517 | https://github.com/luukvanderduim/zbus-lockstep | 纯 Rust 静态链接 | P |
| zbus_macros | 5.19.0 | V | MIT | V:8531 | https://github.com/z-galaxy/zbus/ | 纯 Rust 静态链接 | P |
| zbus_macros | 6.5.0 | V | MIT | V:8546 | https://github.com/z-galaxy/zbus/ | 纯 Rust 静态链接 | P |
| zbus_names | 4.3.5 | V | MIT | V:8558 | https://github.com/z-galaxy/zbus/ | 纯 Rust 静态链接 | P |
| zbus_utils | 6.1.0 | V | MIT | V:8569 | https://github.com/z-galaxy/zbus/ | 纯 Rust 静态链接 | P |
| zbus_xml | 5.2.1 | V | MIT | V:8582 | https://github.com/z-galaxy/zbus/ | 纯 Rust 静态链接 | P |
| zcheapstr | 1.4.0 | V | MIT | V:8594 | https://github.com/z-galaxy/zcheapstr/ | 纯 Rust 静态链接 | P |
| zed-font-kit | 0.14.1-zed | V | MIT OR Apache-2.0 | V:8603 | https://github.com/servo/font-kit | 纯 Rust 静态链接 | P |
| zed-scap | 0.0.8-zed | V | MIT | V:8628 | https://github.com/helmerapp/scap | 纯 Rust 静态链接 | P |
| zed-xim | 0.4.0-zed | V | MIT | V:8650 | https://github.com/Riey/xim-rs | 纯 Rust 静态链接 | P |
| zeno | 0.3.3 | V | Apache-2.0 OR MIT | V:8664 | https://github.com/dfrg/zeno | 纯 Rust 静态链接 | P |
| zerocopy | 0.8.65 | V | BSD-2-Clause OR Apache-2.0 OR MIT | V:8670 | https://github.com/google/zerocopy | 纯 Rust 静态链接 | P |
| zerocopy | 0.8.66 | L | BSD-2-Clause OR Apache-2.0 OR MIT | L:8905 | https://github.com/google/zerocopy | 纯 Rust 静态链接 | P |
| zerocopy-derive | 0.8.65 | V | BSD-2-Clause OR Apache-2.0 OR MIT | V:8679 | https://github.com/google/zerocopy | 纯 Rust 静态链接 | P |
| zerocopy-derive | 0.8.66 | L | BSD-2-Clause OR Apache-2.0 OR MIT | L:8914 | https://github.com/google/zerocopy | 纯 Rust 静态链接 | P |
| zerofrom | 0.1.8 | V | Unicode-3.0 | V:8690 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| zerofrom-derive | 0.1.8 | V | Unicode-3.0 | V:8699 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| zeroize | 1.9.2 | V | Apache-2.0 OR MIT | V:8711 | https://github.com/RustCrypto/utils | 纯 Rust 静态链接 | P |
| zeroize_derive | 1.5.0 | V | Apache-2.0 OR MIT | V:8720 | https://github.com/RustCrypto/utils | 纯 Rust 静态链接 | P |
| zerotrie | 0.2.5 | V | Unicode-3.0 | V:8731 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| zerovec | 0.11.9 | V | Unicode-3.0 | V:8743 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| zerovec-derive | 0.11.7 | V | Unicode-3.0 | V:8755 | https://github.com/unicode-org/icu4x | 纯 Rust 静态链接 | U |
| zlib-rs | 0.6.9 | V | Zlib | V:8766 | https://github.com/trifectatechfoundation/zlib-rs | 纯 Rust 静态链接 | P |
| zmij | 1.0.23 | AV | MIT | A:1009 V:8772 | https://github.com/dtolnay/zmij | 纯 Rust 静态链接 | P |
| zruntime | 0.2.4 | V | MIT | V:8778 | https://github.com/z-galaxy/zruntime | 纯 Rust 静态链接 | P |
| zune-core | 0.4.12 | V | MIT OR Apache-2.0 OR Zlib | V:8791 | (none) | 纯 Rust 静态链接 | P |
| zune-core | 0.5.3 | V | MIT OR Apache-2.0 OR Zlib | V:8797 | https://github.com/etemesi254/zune-image | 纯 Rust 静态链接 | P |
| zune-inflate | 0.2.54 | V | MIT OR Apache-2.0 OR Zlib | V:8803 | (none) | 纯 Rust 静态链接 | P |
| zune-jpeg | 0.4.21 | V | MIT OR Apache-2.0 OR Zlib | V:8812 | https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg | 纯 Rust 静态链接 | P |
| zune-jpeg | 0.5.15 | V | MIT OR Apache-2.0 OR Zlib | V:8821 | https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg | 纯 Rust 静态链接 | P |
| zvariant | 5.15.1 | V | MIT | V:8830 | https://github.com/z-galaxy/zbus/ | 纯 Rust 静态链接 | P |
| zvariant_derive | 5.15.1 | V | MIT | V:8846 | https://github.com/z-galaxy/zbus/ | 纯 Rust 静态链接 | P |
| zvariant_utils | 4.2.0 | V | MIT | V:8859 | https://github.com/z-galaxy/zbus/ | 纯 Rust 静态链接 | P |

### §4.2 特殊许可证点评

- **MPL-2.0（11 包）**：`uniffi*` 8 包（apple 锁，`uniffi 0.32.2` 全家）+ `cbindgen 0.28.0`、`dwrote 0.11.5`、`option-ext 0.2.0`（gpui 锁；cbindgen 系构建依赖，dwrote/option-ext 系 Windows 平台依赖）。MPL-2.0 与 GPL-3.0 兼容（MPL §3.3 次级许可）；义务是文件级 copyleft：这 11 个包的源码保持可得（crates.io + Cargo.lock pin 即满足），修改其中文件需标注。结论：允许清单收录，无需例外。
- **Unicode-3.0（22 包）+ `(MIT OR Apache-2.0) AND Unicode-3.0`（2 包）**：icu/unicode 数据表。Unicode 数据许可宽松（保留声明即可）。注：全树无 `Unicode-DFS-2016` 字符串，特此记录。允许清单收录。
- **CC0-1.0**：`notify 8.2.2`、`tiny-keccak 2.0.2`；另 `imgref`（CC0 OR Apache-2.0）、`dunce`（CC0 OR MIT-0 OR Apache-2.0）取宽松分支。公有领域，无义务。允许清单收录。
- **ISC**：`inotify 0.11.5`、`inotify-sys 0.1.8`、`libloading 0.8.9`、`rustls-webpki 0.103.17`、`untrusted 0.9.0` + `ring`（Apache-2.0 AND ISC）+ rustls 四件套析取分支。ISC = 简化 BSD 系，宽松。允许清单收录。
- **0BSD**：`enum-iterator 2.3.0`、`enum-iterator-derive 1.5.0`、`adler2`（0BSD OR MIT OR Apache-2.0）。无义务。允许清单收录。
- **Unlicense**：`memchr`、`byteorder*`、`ignore`、`globset`、`walkdir`、`same-file`、`termcolor`、`winapi-util`、`jiff*` 五件套等（`OR MIT` / `/MIT` 析取）。公有领域，允许清单收录。
- **`(MIT OR Apache-2.0) AND NCSA`**：`libfuzzer-sys 0.4.13`（仅 fuzz 构建依赖）。NCSA = 伊利诺伊大学/NCSA 开源许可（BSD 系），合取两边都宽松。允许清单收录。
- **Apache-2.0 OR BSL-1.0**：`ryu 1.0.23`（BSL = Boost 软件许可，宽松）。允许清单收录。
- **MIT OR Apache-2.0 OR LGPL-2.1-or-later**：`r-efi 5.3.0/6.0.0`。取 MIT/Apache 分支，不触发 LGPL 义务。允许清单收录。
- **Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT**：`cbindgen` 依赖链等。LLVM 例外只放宽，允许清单收录。
- **Zlib 族**：objc2 0.3 系（`Zlib OR Apache-2.0 OR MIT`）、`bytemuck`、`dispatch2`、`zune-jpeg`（三向析取）、`Zlib` 单项。宽松，允许清单收录。
- **BSD 族**：`BSD-2/3-Clause` 及与 Apache/MIT 的析取合取共 6 种。宽松，允许清单收录。
- **E1 — `self_cell 1.3.0`（`Apache-2.0 OR GPL-2.0-only`）**：全树唯一含 GPL 的第三方 crate。GPL-2.0-only 与 GPL-3.0 不兼容，但析取允许我们只取 Apache-2.0 分支；**永不取 GPL-2.0-only 分支**。因「含不兼容分支」不进允许清单，走例外清单 pin 包名+license（`licenses-exceptions.txt` 第 1 条有效行）。
- **W — 自有包（3 个，license 为空）**：`lightamer-rust-spike`、`lightamer-bridge`、`gpui-viewport-spike`。项目代码本身 GPL-3.0-or-later，仅缺 `license` 字段；脚本对空字段按 FAIL 处理，故走例外清单 pin `(empty)`；产品工作区建好、字段补齐后退役。

### §4.3 gpui 族（版本钉死）

`gpui-kit 0.11.0` + `gpui-fast 0.1.19` 全家 + `gpui-pre 0.3.14` 全家（zed 上游包改名，`repository = github.com/zed-industries/zed`）+ `gpui-component/gpui-base` 0.11.0，license 字段实测全部为 `Apache-2.0`**非空**——T1 转述的「crates.io 空字段」注记已过时，以本次实测为准。版本锁死：升级任一 gpui 包必须重跑视口 spike 并更新本表（T1 处置沿用）。

### §4.4 objc2 / metal（Apple 模块预备）

`objc2 0.6.5` MIT；`objc2-* 0.3.2` 全家 `Zlib OR Apache-2.0 OR MIT`（另有 0.2.2/0.5.3 双版本并存，MIT，系 gpui-pre 依赖链带入）；`metal 0.29.0` MIT OR Apache-2.0。A6 落地时只允许出现在 `lightamer-apple`（T1 处置沿用）。

---

## §5 未来依赖登记（只登记许可证，不做取舍）

证据 = crates.io API `GET /api/v1/crates/<name>/<version>` 的 `license` 字段（2026-11-26 实测，需 `User-Agent` 头，直连经既有代理环境 200）。

| 依赖 | 版本（max_version） | 许可证 | 来源 | 备注 |
|---|---|---|---|---|
| `rusqlite` | 0.43.0 | MIT | github.com/rusqlite/rusqlite | T1 口径 bundled：SQLite 本体公有领域，crate 层 MIT；静态链接无义务 |
| `libsqlite3-sys` | 0.40.0 | MIT | github.com/rusqlite/rusqlite | rusqlite 的 bundled 后端，登记以备 A2 |
| `jpeg-encoder` | 0.7.1 | (MIT OR Apache-2.0) AND IJG | github.com/vstroebel/jpeg-encoder | **合取含 IJG**（Independent JPEG Group 许可，需保留其声明）；已预收进允许清单 |
| `xmp_toolkit` | 1.12.1 | MIT OR Apache-2.0 | github.com/adobe/xmp-toolkit-rs | 注意：crate 许可之外，底层 Adobe XMP SDK（C++）另有 BSD 类许可，A4a 定案时以实际构建核 |
| `xmpkit` | 0.1.6 | MIT OR Apache-2.0 | github.com/cavivie/xmpkit | 年轻纯 Rust 包，A4a 三测 |
| XML 直改（不引入库） | — | —（用已在锁中的 `quick-xml 0.41.0`，MIT） | 见 §4.1 表 | 无新增许可 |
| `crossbeam` / `crossbeam-channel` | 0.8.5 / 0.5.17 | MIT OR Apache-2.0 | github.com/crossbeam-rs/crossbeam | 锁中暂无，先登记 |
| `gpui`（zed 原版） | 0.2.2 | Apache-2.0 | github.com/zed-industries/zed | 仅登记；实际用 longbridge 系（§4.3），不取舍 |
| `image` / `png` / `tiff` / `flate2` / `zune-jpeg` | 见锁（0.25.10 / 0.17.16+0.18.1 / 0.11.3 / 1.1.11 / 0.4.21+0.5.15） | MIT（tiff）/ MIT OR Apache-2.0（其余，zune-jpeg 另 OR Zlib） | 见 §4.1 表 | 已在锁中，不复述证据 |
| `rayon` / `serde` / `parking_lot` / `bytemuck` / `thiserror` / `clap` / `tracing` | 见锁 | MIT OR Apache-2.0（bytemuck 另 OR Zlib；tracing MIT） | 见 §4.1 表 | 已在锁中 |

---

## §6 其它 C 库与数据包

### lensfun（代码与数据双许可）

| 项目 | 结论 |
|---|---|
| 代码（`libs/`） | `LGPL-3.0`（按 only 口径执行）。证据：① 官方手册 `lensfun.github.io/manual/latest/license.html`：`licensed under the terms of the GNU Lesser General Public License, version 3`，全文无 or-later 表述；② GitHub API `repos/lensfun/lensfun` 的 `license.spdx_id = LGPL-3.0`；③ 源码头（如 `libs/lensfun/modifier.cpp`）仅版权声明、无 or-later 授权语 |
| 应用（`apps/`） | GPL-3.0（我们不用 apps，只用 libs） |
| 测试/工具 | 公有领域（`tests/`/`tools/`） |
| 数据库（`data/`） | `CC-BY-SA-3.0`，与代码分离。证据：同手册页 `The lens database is licensed under the Creative Commons Attribution-Share Alike 3.0 license`。**代码与数据是两个许可证**：数据独立文件分发、保留署名与原许可，不并入 GPL 代码 |
| darktable 钉的版本 | **dt 不钉版本**：`cmake/modules/FindLensFun.cmake`（40 行）无版本要求，走系统库（pkg-config `lensfun`）。「以 dt 钉住版本为准」一条无 pin 可取——我们采用系统/源码包最新稳定版 + 本表登记，A2 定版时补版本号 |
| 链接与义务 | LGPLv3 §4 + 整体 GPL-3.0 分发（LGPLv3 = GPLv3 + 附加许可，可升 GPL-3.0）。动态或静态均可；静态时整体 GPL-3.0 即合规。数据文件署名 + CC-BY-SA 保留 |
| 纯 Rust 替换 | **无 T1 登记的候选，保留 C 库**。替换评估（自研求解/读 DB）留待 lens 移植波（T7 #7），本波不断言有无第三方 Rust 实现 |

### lcms2

| 项目 | 结论 |
|---|---|
| 许可证 | `MIT`。证据：`github.com/mm2/Little-CMS` 的 `LICENSE` 首行 `MIT License`（Copyright Marti Maria）；GitHub API `license.spdx_id = MIT` |
| darktable 用法 | 系统库（`cmake/modules/FindLCMS2.cmake`），无版本 pin |
| 链接与义务 | 静态链接，保留版权与许可文本 |
| 纯 Rust 替换 | **无成熟候选，保留**。ICC CMM 无 T1 登记的纯 Rust 实现；替换评估留待 colorin 移植波，本波不推荐 |

### 不引入的 C 库

- `libpng/libtiff/libjpeg`：不引入 C 库，用纯 Rust `png`/`tiff`/`jpeg-encoder`（§4.1/§5）。
- `exiv2`：不采用（XMP 选型见 T6/A4a）。

---

## §7 T1 逐项对账

| T1 行 | 结论 | 位置 |
|---|---|---|
| rawspeed | `LGPL-2.1-or-later`（证伪 LGPL-3.0 说法）；静态链接整体 GPL-3.0 | §3 |
| lensfun | 代码 LGPL-3.0（only 口径）/ 数据 CC-BY-SA-3.0；dt 无版本 pin | §6 |
| lcms2 | MIT | §6 |
| libpng/libtiff/libjpeg | 纯 Rust 替代，许可已登记 | §4.1/§5/§6 |
| exiv2 | 不采用 | §6 |
| XMP 库 | 三候选许可已登记，不取舍 | §5 |
| SQLite | rusqlite MIT + bundled 公有领域 | §5 |
| gpui 族 | Apache-2.0，字段非空（更正空字段注记），版本钉死 | §4.3 |
| objc2/metal | MIT / Zlib OR Apache-2.0 OR MIT / MIT OR Apache-2.0 | §4.4 |
| image 编解码组 | 全登记（含 jpeg-encoder 的 IJG 合取） | §4.1/§5 |
| 基础设施组 | 全登记（crossbeam 系 crates.io 补登记） | §4.1/§5 |
| darktable 移植 | GPL-3.0-or-later，同变体 | §2 |

---

## §8 再生成方法

- 本表 §4.1 由 `cargo metadata --locked --offline` 生成（命令见 §4.1），锁更新后跑 `cargo deny check`；新增 license 先过 §1 政策再进 `deny.toml` 允许清单（TIDY-1 前是 `Scripts/check-licenses.sh <workspace>`，已退役）。
- C 库/数据包无 cargo 元数据，版本变更时人工更新 §3/§6 并在 `NOTICE` 同步。
- `NOTICE` 的第三方 crate 清单 = 本表 §4.1 + §5 的发布态摘要，以 `cargo deny check` 退出 0 为准（TIDY-1 前对账口径是 `check-licenses.sh` 的 `total=`，随脚本退役）。

---

## §9 A5 新增依赖采用记录（2026-11-26，lane A5，append-only）

- `lightamer-cli` 新增直接依赖 `png 0.18.1`（16 位 PNG 解码，`cmp` 用；纯 Rust，无系统库）。
- 传递引入 10 个 crate：`adler2 2.0.1`、`bitflags 2.13.2`、`cfg-if 1.0.5`、`crc32fast 1.5.6`、
  `fdeflate 0.3.7`、`flate2 1.1.11`、`miniz_oxide 0.8.9`、`miniz_oxide 0.9.1`、
  `simd-adler32 0.3.10`、`zlib-rs 0.6.9`（`cargo tree -p lightamer-cli` 实测）。
- 上述 11 个（名，版本）**全部已在 §4.1 登记且版本逐字相同**（`png 0.18.1` 见 V:5063 行等），
  无需追加表行；`Scripts/check-licenses.sh` 实测 `allow=50 exception=0 fail=0`，退出 0，
  无新增 license 字符串（`MIT OR Apache-2.0` / `MIT` / `Zlib` / `0BSD OR MIT OR Apache-2.0` 均在允许清单）。

---

## §10 A6 新增依赖采用记录（2026-11-26，lane A6，append-only）

- `lightamer-apple` 在 `[target.'cfg(target_os = "macos")'.dependencies]` 新增 8 个直接依赖
  （版本钉 spike 锁表逐字）：`objc2 0.6.5`、`objc2-foundation 0.3.2`、
  `objc2-core-foundation 0.3.2`、`objc2-core-graphics 0.3.2`、`objc2-metal 0.3.2`、
  `objc2-core-image 0.3.2`、`objc2-image-io 0.3.2`、`objc2-vision 0.3.2`
  （`cargo tree -p lightamer-apple --target aarch64-apple-darwin` 实测）。
- 传递引入 11 个 crate：`block2 0.6.2`、`dispatch2 0.3.1`、`libc 0.2.191`、
  `objc2-encode 4.1.0`、`objc2-av-foundation 0.3.2`、`objc2-core-audio 0.3.2`、
  `objc2-core-audio-types 0.3.2`、`objc2-core-media 0.3.2`、`objc2-core-ml 0.3.2`、
  `objc2-core-video 0.3.2`、`objc2-io-surface 0.3.2`（`cargo metadata` 实测；
  `bitflags 2.13.2` 已在 A5 登记，不计入）。
- 上述 19 个（名，版本）**全部已在 §4 登记且版本逐字相同**（`objc2 0.6.5`、
  各 `0.3.2` 绑定、`block2 0.6.2`、`dispatch2 0.3.1`、`libc 0.2.191` 均见 §4 表），
  无需追加表行；`Scripts/check-licenses.sh` 实测 `allow=69 exception=0 fail=0`，退出 0，
  无新增 license 字符串（`MIT` / `Zlib OR Apache-2.0 OR MIT` / `MIT OR Apache-2.0` 均在允许清单）。

---

## §11 A7a 新增依赖采用记录（2026-11-26，lane A7a，append-only）

- `lightamer-engine` 新增 5 个直接依赖（`cargo tree -p lightamer-engine --depth 1` 实测）：
  工作区内 `lightamer-history`、`lightamer-iop-traits`、`lightamer-registry`，外部 `serde 1.0.229`、
  `serde_json 1.0.154`；`lightamer-cli` 新增 2 个直接依赖（同命令对 `lightamer-cli` 实测）：
  工作区内 `lightamer-engine`，外部 `serde_json 1.0.154`。
- 上述外部（名，版本）**全部已在 §4 登记且版本逐字相同**（`serde 1.0.229` 见 A:657 行等，
  `serde_json 1.0.154` 见 A:687 行等；A4b 已采用，锁文件只增依赖边、无新增 crate），
  无需追加表行；`Scripts/check-licenses.sh` 实测退出 0，
  无新增 license 字符串（`MIT OR Apache-2.0` 在允许清单）。

---

## §12 A7b 新增依赖采用记录（2026-11-26，lane A7b，append-only）

- `lightamer-gpui` 新增 3 个直接依赖（`cargo tree -p lightamer-gpui --depth 1` 实测）：
  工作区内 `lightamer-apple`、`lightamer-engine`，外部 `gpui-kit =0.11.0`（`gpui-fast` 特性，
  解析出 `gpui-fast 0.1.19` 一族，与 gpui-viewport spike 钉死的版本逐字相同）。
- `lightamer-apple` 在 `[target.'cfg(target_os = "macos")'.dependencies]` 新增 2 个直接依赖：
  `objc2-app-kit =0.3.2`、`objc2-quartz-core =0.3.2`（与既有七个框架绑定同 0.3.2 线；
  传递引入 `objc2-cloud-kit 0.3.2`、`objc2-core-data 0.3.2`、`objc2-core-text 0.3.2`）。
  spike 另用的 `metal 0.29` 与 `core-graphics-types 0.1.3` 本波未引入（渲染走既有的
  `objc2-metal`，几何类型走既有的 `objc2-core-foundation`）。
- 本仓锁共 848 包，其中第三方 819 个（`cargo metadata` 实测；检查总数此前为 69）；与 §4 表逐 `(名，版本)`
  比对，仅 4 个未登记（全是版本漂移，名已在册）：`ahash 0.8.14`（spike 锁 0.8.13）、
  `sha2 0.11.2`（在册 0.10.9/0.11.1）、`zerocopy 0.8.66` 与 `zerocopy-derive 0.8.66`
  （在册 0.8.65）。上述 4 个已按表列格式追加表行（锁列记 `L`，证据列 `L:<行>` 指本仓
  `Cargo.lock` 的 `[[package]]` 起始行；`L` 记法自本节起生效，不改 §4.1 既有行）。
- 4 个新行许可证（`MIT OR Apache-2.0` / `BSD-2-Clause OR Apache-2.0 OR MIT`）逐条核过，
  全部已在 `Scripts/licenses-allow.txt`；`Scripts/check-licenses.sh` 实测
  `allow=847 exception=1 fail=0`（exception 是沿用的 E1 `self_cell`），退出 0。

---

## §13 B12′-a 新增依赖采用记录（2026-11-26，lane B12′-a，append-only）

- `lightamer-catalog` 新增 3 个直接依赖（`cargo tree -p lightamer-catalog --depth 1` 实测）：
  外部 `rusqlite 0.43.0`（`default-features = false` + `bundled` + `backup`，T-B4 结论）、
  `serde 1.0.229`（`derive` 特性）、`serde_json 1.0.154`；另有开发依赖 `rusqlite` 同行
  （`bundled`，集成测试直读库断言用，不新增锁包）。`serde`/`serde_json` 已在 §4 登记且版本逐字相同。
- 锁文件新增 5 个包（`git diff Cargo.lock` 实测）：`rusqlite 0.43.0`（MIT）、
  `libsqlite3-sys 0.40.0`（MIT）、`fallible-iterator 0.3.0`（MIT/Apache-2.0）、
  `fallible-streaming-iterator 0.1.9`（MIT/Apache-2.0）、`vcpkg 0.2.15`（MIT/Apache-2.0，
  `libsqlite3-sys` 的构建期依赖，`bundled` 下不实际调用）。其余传递依赖
  （`bitflags 2.13.2`、`smallvec 1.16.6`、`cc 1.11.3`、`find-msvc-tools 0.1.15`、
  `shlex 2.0.1`、`pkg-config 0.3.34`）已在 §4 登记且版本逐字相同，不计入。
- 上述 5 个已按表列格式追加表行（锁列 `L`，证据列 `L:<行>` 指本仓 `Cargo.lock` 的
  `[[package]]` 起始行）。5 个许可证表达式（`MIT` / `MIT/Apache-2.0`）逐条核过，
  全部已在 `Scripts/licenses-allow.txt`；`Scripts/check-licenses.sh` 实测
  `allow=852 exception=1 fail=0`（exception 是沿用的 E1 `self_cell`），退出 0。
- 会话 UUID 不引入 `uuid` crate：从 `/dev/urandom` 读 16 字节拼 v4（macOS/Linux 通用），零新增依赖。

## §14 B2-a 新增依赖采用记录（2026-11-27，lane B2-a，append-only）

- `lightamer-decode` 新增 2 个构建期依赖（`cargo tree -p lightamer-decode
  --edges build --depth 1` 实测）：`cmake 0.1.58`（新）、`cc 1.11.3`（复用，
  B12 已锁，版本逐字相同）。两者许可证都是 `MIT OR Apache-2.0`（`cargo
  metadata` 实测），已在 `Scripts/licenses-allow.txt`，无需例外。
- 锁文件新增 1 个包（`git diff Cargo.lock` 实测）：`cmake 0.1.58`（零传递依赖）。
  已按表列格式追加表行（锁列 `L`，证据列 `L:834` 指本仓 `Cargo.lock` 的
  `[[package]]` 起始行）。构建期依赖不进产物。
- rawspeed（C++，非 cargo 包，按 §1.4 登记，不进例外清单）：子模块
  `external/rawspeed` 钉 `0c16fee7772594e98897bded01fc31bc3409b4cb`
  （SSH 地址；`git ls-tree HEAD external/rawspeed` 亲核），许可证
  `LGPL-2.1-or-later`（论证见 §3），静态链接、整体按 `GPL-3.0-or-later`
  分发（与 darktable 同构）。`data/cameras.xml` 随构建拷进产物目录（见
  `docs/DECODE.md` §1）。`NOTICE` 的 rawspeed 条目已补子模块落点行。
- 系统动态库（非 cargo 包，随 Homebrew/Xcode，不进锁表；绝对安装路径，
  无需 rpath）：`pugixml 1.15`（MIT，`LICENSE.md` 亲核）、`libjpeg-turbo
  3.2.0`（BSD-style 双许可，`LICENSE.md` 首节亲核）、`libomp 22.1.7`
  （LLVM OpenMP 运行时，Apache-2.0 w/ LLVM exception）、SDK `zlib`。
  动态链接，不改变整体 GPL-3.0 分发的合规结论（§3 Q2）。
- `Scripts/check-licenses.sh` 实测退出 0（计数见 B2a-REPORT 验收节）。

## §15 B2-b 新增依赖采用记录（2026-11-27，lane B2-b，append-only）

- `lightamer-decode` 新增 4 个运行时依赖（`cargo tree -p lightamer-decode
  --depth 1` 实测）：`kamadak-exif 0.6.2`（新，EXIF 读取）、`png 0.18.1`
  （复用，锁内已有）、`tiff 0.11.3`（复用）、`zune-jpeg 0.5.15`（复用）。
  测试期另增 `jpeg-encoder 0.7.1`（新，JPEG 夹具合成，不进产物）、`flate2
  1.1.11`/`png`/`tiff`（复用）。
- 锁文件新增 3 个包（`git diff Cargo.lock` 实测）：`kamadak-exif 0.6.2`
  （`BSD-2-Clause`）、`mutate_once 0.1.2`（其唯一传递依赖，
  `BSD-2-Clause`）、`jpeg-encoder 0.7.1`（`(MIT OR Apache-2.0) AND IJG`，
  即审计表 §5 预登记的未来依赖表达式，逐字一致）。三者许可证（`cargo
  metadata` 实测）全部已在 `Scripts/licenses-allow.txt`，无需例外。
  已按表列格式追加三行（锁列 `L`，证据列 `L:<行>` 指本仓 `Cargo.lock`
  的 `[[package]]` 起始行）。
- 候选比较（见 B2b-REPORT）：EXIF 在 `kamadak-exif` 与 `rexif 0.7.6`
  （MIT，零依赖）之间实测二选一，前者胜出（解析缩略图 IFD + 类型化
  Tag API + 持续维护）；后者未采用，不进锁。栅格三件全取锁内已有版
  本（`image 0.25.10` 经 `lightamer-gpui` 拉入），零新增。
- `Scripts/check-licenses.sh` 实测退出 0（计数见 B2b-REPORT 验收节）。

## §16 B3-1b 上游对照架采用记录（2026-11-28，lane B3-1b，append-only）

- 新 crate `lightamer-oracle`（Testkit，只许开发依赖）：把上游模块源码逐字抽取
  （`crates/lightamer-oracle/upstream/*.inc`，`tools/extract.sh` 凭 blob 哈希重抽核对）
  编进测试对照库。首批 15 个片段：darktable `release-5.7.0` 的
  `src/iop/rawprepare.c`（blob `b344b027`，11 段）、`src/common/image.c`
  （`05605921`，3 谓词）、`src/imageio/imageio_rawspeed.cc`（`7f7dabe7`，裁切包装）、
  `src/common/dng_opcode.h`（`a57d2c85`，增益图结构体）——以上 GPL-3.0-or-later，
  与本项目同变体；另 rawspeed `ColorFilterArray::shiftDcrawFilter`
 （`external/rawspeed @ 0c16fee7`，blob `f349c81a`）LGPL-2.1-or-later，随整体按
  GPL-3.0-or-later 分发（§3 同构）。对照库只进测试二进制，不进产物。
- 构建依赖只用锁内已有的 `cc 1`（`Cargo.lock` 共 11 个 `+` 行：oracle 一节 6 行 +
  iop-raw 依赖 5 行，`rayon`/`serde_json` 复用锁内已有版，零新外部包）；
  `Scripts/check-licenses.sh` 实测退出 0（计数见 B3-1b-REPORT 验收节）。
- `NOTICE` 末尾有对照架条目；单测对照门（平均绝对差 < 1/65535、
  容差内占比 > 0.9999）沿用计划 golden 门，落在 `lightamer-testkit` 的比较工具里。

## §17 B3-2a 采用记录（2026-11-28，lane B3-2a，append-only）

- 对照架加 19 个 temperature 片段（`temperature.c` 10 段 + 数学/数据 9 段，
  blob 见 `tools/extract.sh` temperature 一节与 `upstream/MANIFEST.md`）：仍
  darktable `release-5.7.0` GPL-3.0-or-later，与本项目同变体；只进测试二进制。
- 新外部依赖 `lcms2 6`（MIT，§6 已登记：`github.com/mm2/Little-CMS` LICENSE 首行），
  经 `lightamer-color` 的 `white_point_from_temp` 薄封装单点调用（上游
  `_spd_daylight` 调的 `cmsWhitePointFromTemp`）。`Cargo.lock` 只增 `lcms2` 与
  `lcms2-sys` 两节（`bytemuck`/`foreign-types`/`cc`/`pkg-config`/`libc` 皆复用锁内已有版）；
  `lcms2-sys` 默认动态链接随本机系统库（Homebrew lcms2 2.19），对照库 C 侧直链同一系统库，
  两边算的是同一个函数。`Scripts/check-licenses.sh` 实测退出 0（计数见 B3-2a-REPORT 验收节）。
- `NOTICE` 对照架条目同步（46 文件）；色温对照门（xy 最大绝对差 < 1e-4，计划卡片值）
  落在 `lightamer-iop-color` 的 `temp_sweep_matches_oracle_xy_and_mul`。

---

## §18 TIDY-1 依赖审查换 cargo-deny（2026-11-29，lane TIDY-1，append-only）

- 工具：`cargo install --locked cargo-deny` 装全局工具（本机 `$CARGO_HOME/bin/cargo-deny`，cargo-deny 0.22.2；`Cargo.lock` 不变，不是工作区依赖）。配置 = 仓库根 `deny.toml`（文件头注验证版本）。
- `licenses.allow`：旧 `Scripts/licenses-allow.txt` 37 种 cargo 字符串的 SPDX 映射（17 个标识：0BSD/Apache-2.0/Apache-2.0 WITH LLVM-exception/BSD-2-Clause/BSD-3-Clause/BSL-1.0/CC0-1.0/GPL-3.0-or-later/IJG/ISC/MIT/MIT-0/MPL-2.0/NCSA/Unicode-3.0/Unlicense/Zlib；cargo 元数据里的 `A/B` 旧式写法由 cargo-deny 按 `A OR B` 读）。
- `licenses.exceptions`：只搬 E1（`self_cell` 取 Apache-2.0 分支，`{ allow = ["Apache-2.0"], crate = "self_cell" }`）；三条 W 例外（spike 工作区自有包 `(empty)`）退役——包不在本锁里，且空字段无法表成 SPDX。旧两份 .txt 冻结保留（§4/§9–§17 引用它们为历史审计依据），不再执行。
- `advisories`：默认配置（RustSec 默认库），零偏离，实测过。
- `bans.multiple-versions = "warn"`（即默认值，显式写出：锁内 81 个多版本 crate 名，多为 gpui 传递依赖，统一是另一波的事；warn 只告警不拦门）。
- `sources`：`unknown-registry/unknown-git = "deny"`（严于默认 warn：锁内 860 包 = 830 crates.io + 30 工作区，零 git/异源，新增异源必须直接失败）；`allow-registry` 显式写 crates.io（即默认值）。
- 接线：`Scripts/rust-ci-lite.sh` 原许可证检查位换 `cargo deny check`；`Scripts/check-licenses.sh` 退役（只管 cargo 许可证，无其它职责；其直接调 `python3` 的问题随退役消失）。
- 验证：`cargo deny check` 退出 0（advisories/bans/licenses/sources 全 ok；70 条 warn 全是多版本树告警，零 error 行）。

## §19 换钉子：对照架片段从 `release-5.7.0` 追到 `679d594f5d`（2026-11-29，lane UP1-a/UP1-b/UP1-c，append-only）

- 用户 2026-11-29 定了规矩（改法 A-29）：上游的改动要跟，只跟影响像素和提交数据的，界面和 OpenCL 的不跟。§16、§17 记的片段当时钉在 `release-5.7.0`；现在 **90 个片段全部钉在 `679d594f5d`**（master，2026-11-22），每个片段的 blob 哈希在 `crates/lightamer-oracle/tools/extract.sh` 和 `upstream/MANIFEST.md` 里，`tools/extract.sh --pincheck` 断言没有别的版本（rawspeed 自己的钉子 `0c16fee7` 除外，仍是 §16 那一条）。
- 许可证不变：darktable GPL-3.0-or-later，和本项目同变体；只进测试二进制，不进产物。`NOTICE` 里对照架那一条已经写成 `679d594f5d`。
- 这一轮没有新增依赖，`Cargo.lock` 不变。
- 官方对照包 5.6.2 的行为和 `679d594f5d` 不再一致（temperature、highlights 的参数布局在 master 上变了）：整条管线对照要用基线源码自己构建的那一份，见 `docs/ORACLE-BASELINE.md` 顶上的现状说明。

## §20 自建基线对照二进制（2026-12-02，lane B5-0，append-only）

- 来源：darktable 提交 `679d594f5d93cde043703ba8ff26873d0e475905`（master，2026-11-22），GPL-3.0-or-later，与本项目同变体；rawspeed 子模块 `0c16fee7772594e98897bded01fc31bc3409b4cb`。从 GitHub 公开仓按提交号浅取（无凭据），装在本机 `<spike>/oracle/dt-679d594f5d`。
- 用途：整条管线（B5 起的 colorin / colorout / gamma 及其后全链）的 CPU 对照；只在开发机当对照工具用，**不进产物、不分发**。它是本机路径上的独立二进制，不被 `lightamer-cli`、`crates/` 或发布物引用。
- 许可义务：源码构建物随源码受 GPL-3.0-or-later 约束；本仓库只提交钉点文件 `Scripts/oracle-baseline.lock`（版本/提交/选项事实），不提交二进制，也不把它链接进本项目。构建所需依赖全部是本机已有的 Homebrew/系统库，未新增任何 crate，`Cargo.lock` 不变。
- 构建选项（事实）：`Release`，`USE_OPENCL=OFF`、`USE_LUA=OFF`、`USE_XCF=OFF`，`USE_LIBRAW=ON` + `DONT_USE_INTERNAL_LIBRAW=ON`（系统 LibRaw 0.22.1；该提交关掉 LibRaw 会编译失败），OpenMP 走 `/opt/homebrew/opt/libomp`。细节与验收输出见 `.work/gsd/phases/rust-core/waves/B50-REPORT.md`。

## §21 换钉至 0217b5f1d5 与 rawspeed b94b92bf6（2026-12-02，lane UP2-a，append-only）

- 来源：darktable 提交 `0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`（master，2026-12-01；`git describe` = `release-5.7.0-2346-g0217b5f1d5`），GPL-3.0-or-later，与本项目同变体；rawspeed 子模块升到该提交 gitlink 的 `b94b92bf65996b7364b1f62950578fefea1fd299`（LGPL-2.1-or-later，见 NOTICE 的 rawspeed 条）。
- 范围：对照架 `crates/lightamer-oracle/` 全部 164 行清单换钉（156 个 `.inc`，其中 2 行是同一个新的 `mixf.inc`，分属 highlights 与 colorin 清单）；14 个上游文件的 blob 与行范围变化（`math.h`、`darktable.h`、`box_filters.cc`、`fast_guided_filter.h`、`colorspaces.h`、`colorspaces_inline_conversions.h`、`iop_profile.c/.h`、`colorin.c`、`demosaic` 的 `rcd.c`/`capture.c`、`laplacian.c`、`temperature.c`、`pixelpipe_hb.c`）。`rcd.c`/`capture.c`/`box_filters.cc`/`iop_profile.c` 的文件内 pragma 被上游删除，对照架片段随之去掉；oracle 原本就用 `-ffp-contract=off -fno-fast-math` 编译，现在这些文件与上游按目标关闭 fast-math 的浮点身份收敛。
- 许可不变：darktable 片段仍 GPL-3.0-or-later、rawspeed `shiftDcrawFilter` 仍 LGPL-2.1-or-later；只进测试二进制，不进产物。逐字片段保留原版权头，转写文件补 `Modified for Lightamer: 2026-12-02 re-pinned …`。
- 依赖：零新增，`Cargo.lock` 不变；`external/rawspeed` 只是 gitlink 升级（`data/cameras.xml`、`data/cameras.xsd`、`ArwDecoder.cpp` 4 行；`ColorFilterArray.cpp` 零改动）。
- 验证：六模块 `tools/extract.sh <m> --check` 全 `OK`，`--pins` 仅显示 `dt|0217b5f1d5` 与 `rs|b94b92bf…`，`--pincheck` 输出 `PINCHECK OK`；六模块对照门与六模块链门 `max_abs=0`、`bitwise=1.0`；`lightamer-decode` 重编后 `cameras.xml` 与子模块文件 sha256 相同（`ed2c24f0…8f2f86b`）。

## §22 自建基线对照二进制换钉至 0217b5f1d5（2026-12-02，lane UP2-b，append-only）

- 来源：darktable 提交 `0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`（master，2026-12-01；`git describe` = `release-5.7.0-2346-g0217b5f1d5`），GPL-3.0-or-later，与本项目同变体；rawspeed 子模块 `b94b92bf65996b7364b1f62950578fefea1fd299`（LGPL-2.1-or-later）。从 GitHub 公开仓按提交号浅取（无凭据），装在本机 `<spike>/oracle/dt-0217b5f1d5`；旧钉 `dt-679d594f5d` 的构建与安装目录已删除。
- 用途：整条管线（B5 起的 colorin / colorout / gamma 及其后全链）的 CPU 对照；只在开发机当对照工具用，**不进产物、不分发**。它是本机路径上的独立二进制，不被 `lightamer-cli`、`crates/` 或发布物引用。
- 许可义务：源码构建物随源码受 GPL-3.0-or-later 约束；本仓库只提交钉点文件 `Scripts/oracle-baseline.lock`（版本/提交/选项事实），不提交二进制，也不把它链接进本项目。构建所需依赖全部是本机已有的 Homebrew/系统库，未新增任何 crate，`Cargo.lock` 不变。
- 构建选项（事实）：`Release`，`USE_OPENCL=OFF`、`USE_LUA=OFF`、`USE_XCF=OFF`，`USE_LIBRAW=ON` + `DONT_USE_INTERNAL_LIBRAW=ON`（系统 LibRaw 0.22.1），OpenMP 走 `/opt/homebrew/opt/libomp`；额外 `-Wno-unused-function`（该提交在 `USE_OPENCL=OFF` 下 `src/develop/tiling.c` 的 OpenCL 专属静态函数触发上游 `-Werror`；只压诊断，不改代码生成与优化/浮点旗标）。细节与验收输出见 `.work/gsd/phases/rust-core/waves/UP2b-REPORT.md`。

## §23 colorout / gamma / iop_profile 转写与对照（2026-12-02，lane B5-2，append-only）

- 来源：darktable 提交 `0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`（master，2026-12-01），GPL-3.0-or-later，与本项目同变体。
- 转写（产品纯 Rust）：`src/iop/colorout.c` 的 CPU 路径（v5 参数、Lab 直通、NONE 直通、矩阵快路径 + 无界 TRC 外推、lcms2 回退；GUI/OpenCL/软打样/色域警告/显示窗口/HDR PQ-HLG 不转写，按类型拒绝）→ `crates/lightamer-iop-color/src/modules/colorout/mod.rs`；`src/iop/gamma.c` 的正常 `_copy_output` 路径（掩膜/通道显示留 B14）→ `crates/lightamer-iop-display/src/modules/gamma/mod.rs`；`src/common/iop_profile.c` 的 `dt_ioppr_transform_image_colorspace` CPU 路径（RGB→Lab / Lab→RGB 的矩阵腿与 lcms2 腿）→ `crates/lightamer-color/src/transform.rs`。保留原版权声明与 GPL-3.0-or-later，文件头标注 `Modified for Lightamer`。
- 对照架（只进测试）：新增 20 个逐字片段（`colorout_*` 9 个、`gamma_*` 3 个、`iopprofile_hdr/lcms2rgb/lcms2/matrix/matrixdispatch/transform` 6 个、`iop_instance_id`/`iop_colorspace_name` 2 个、`colorspaces_lablinear` 1 个），全部钉 `0217b5f1d5`；`tools/extract.sh` 清单 164 → 185 行，`--pincheck` 通过。对照架链接系统 lcms2（Homebrew），与 Rust 侧同一动态库。
- 依赖：零新增外部 crate。`Cargo.lock` 只更新工作区成员的内部边：`lightamer-cli`（+geom/pipeline/iop-raw/iop-color/iop-display）、`lightamer-color`（+rayon）、`lightamer-pipeline`（+lightamer-color）；包集合与版本零变化。
- 验证：`colorin → RGB↔Lab → colorout` 全链在 A7R5 真瓦片上对 `dt-0217b5f1d5` 整链门 `mean_lsb < 1.0`、`in_tol > 0.9999`、通道均值差 `< 1/255`；模块级 `colorout`/`gamma` 对对照架 `max_abs = 0`；整帧/分块/流式三路逐字节相等。

## §24 interpolation / finalscale / dither 转写与对照（2026-12-03，lane B6-1，append-only）

- 来源：darktable 提交 `0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`（master，2026-12-01），GPL-3.0-or-later，与本项目同变体。
- 转写（产品纯 Rust）：`src/common/interpolation.c` 的 CPU 标量路径（`_maketaps_bilinear/bicubic/lanczos`、`_compute_upsampling_kernel`、`_compute_downsampling_kernel`、`dt_interpolation_compute_pixel4c`、`_prepare_resampling_plan`、`_resample`、`dt_interpolation_resample{,_roi,_tile}`；OpenCL/`compute_sample`/mask 重采样不转写）→ `crates/lightamer-raster/src/interpolation.rs`；`src/iop/finalscale.c`（flags、RGB 声明、`modify_roi_in`、`tiling_callback`、CPU `process` 分发、`commit_params` 使能谓词；OpenCL/`distort_mask`/gui-fullpipe 分支无对应）→ `crates/lightamer-iop-display/src/modules/finalscale/mod.rs`；`src/iop/dither.c` + `src/common/tea.h`（`_process_random` + `encrypt_tea`/`tpdf`、`_get_posterize_levels`、`_get_dither_parameters`、`_process_floyd_steinberg` 慢臂、`_process_posterize`、`process` 分发、`commit_params`；OpenCL/预设/GUI 不转写）→ `crates/lightamer-iop-display/src/modules/dither/mod.rs`。保留原版权声明与 GPL-3.0-or-later，文件头标注 `Modified for Lightamer`。
- 对照架（只进测试）：新增 36 个逐字片段（`interpolation_*` 12 个 + `vector_sin` + `alloc_align_float`、`finalscale_*` 7 个 + `clip_zoom` + `pipe_canvas_pred`、`dither_*` 10 个 + `tea` + `imageio_levels` + `dither_math`），全部钉 `0217b5f1d5`；`tools/extract.sh` 清单 185 → 221 行，`--pincheck` 通过。`finalscale` 的 tiling 回调未逐字节抽取（TU 内从逐字的 `_tiling_factor` 按原文七赋值重放，门逐字段比对）；TEA 线程态助手与 OpenCL/GUI 段不抽取。
- 依赖：零新增外部 crate。`Cargo.lock` 只更新工作区成员的内部边：`lightamer-raster`（+geom/rayon/oracle-dev/testkit-dev）、`lightamer-iop-display`（+geom/raster）、`lightamer-pipeline`（+iop-display-dev）；包集合与版本零变化。
- 验证：`interpolation` 56 组（4 滤波器 × 缩小/非整数比/放大 × plain/roi/tile × pixel4c）对对照架 `max_abs = 0`；`finalscale` 几何 + tiling 逐字段相等、像素 13 组逐位相等；`dither` 77 组逐位相等（random 8 + posterize 7 + FS 54 + FSAUTO 7 + chain 1）；详见 `.work/gsd/phases/rust-core/waves/B61-REPORT.md`。

## §25 overexposed / RGB↔RGB 转写与对照（2026-12-03，lane B6-2，append-only）

- 来源：darktable 提交 `0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`（master，2026-12-01），GPL-3.0-or-later，与本项目同变体。
- 转写（产品纯 Rust）：`src/iop/overexposed.c` 的 CPU 路径（flags、RGB 声明、指示色表 + `_indicator_colors`、Full 管使能门、四裁剪臂、tiling 回调；OpenCL/掩膜显示/GUI 不转写，设置面走引擎 `display.set` 不入照片历史）→ `crates/lightamer-iop-display/src/modules/overexposed/mod.rs`；`src/common/iop_profile.c` 的 `dt_ioppr_transform_image_colorspace_rgb`（同内容拷贝、双矩阵快路径、lcms2 回落）与 `iop_profile.h` 的 `dt_ioppr_rgb_luminance`（TRC 解码 + `matrix_in[1]` 行）→ `crates/lightamer-color/src/transform.rs`（`RgbConverter`/`rgb_luminance`）；`colorout` 发布有效输出配置 → `PipeState::output_profile`（`pipe->output_profile_info` 对应）。保留原版权声明与 GPL-3.0-or-later，文件头标注 `Modified for Lightamer`。
- 对照架（只进测试）：新增 14 个逐字片段（`overexposed_*` 5 个、`iopprofile_matrixrgb`/`rgb2rgb`/`current`/`pipeget`/`outpipe`/`rgb` 6 个、`overexposed_devtypes`/`colorspaces_encoding`/`alloc1_align_type` 3 个）+ `iopprofile_inline.inc` 行范围拓宽 327-405 → 327-424；`tools/extract.sh` 新增 `overexposed` 模块 14 行（含 `iopprofile_current`/`pipeget` 的管位查找段；中途退役 2 个误抽行：`overexposed_dev.inc` 的 dev 结构体段与 `colorspaces_encoding.inc` 的越界头，另 E-1 补回 current/pipeget 2 行），清单净 221 → 235，全部钉 `0217b5f1d5`，`--pincheck` 通过。scope（histogram）查找与窗口设备端为 TU 胶水（per-call 钉 scope info、device 钉 sRGB，与产品同口径），OpenCL/GUI/导出配置段不抽取。
- 依赖：零新增外部 crate。`Cargo.lock` 只更新工作区成员的一条内部边：`lightamer-iop-display`（+lightamer-color）；包集合与版本零变化。
- 验证：`overexposed` 4 模式 × 3 配色 × 2 阈值 × 2 尺寸（48 组）+ 跨空间 16 组对对照架 `max_abs = 0`（逐位）、tiling 逐字段相等、非 Full 管种原样透传；详见 `.work/gsd/phases/rust-core/waves/B62-REPORT.md`。

## §26 gaussian IIR / bilinear 转写与对照（2026-12-03，lane B7-1，append-only）

- 来源：darktable 提交 `0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`（master，2026-12-01），GPL-3.0-or-later，与本项目同变体。
- 转写（产品纯 Rust）：`src/common/gaussian.c` 的 Deriche IIR 路径（`_compute_gauss_params`、`dt_gaussian_init`、`dt_gaussian_blur`、`dt_gaussian_blur_4c`、`dt_gaussian_free`；9×9 直接卷积/Young-van Vliet/OpenCL 不转写）→ `crates/lightamer-raster/src/gaussian.rs`；`src/common/fast_guided_filter.h` 的 `interpolate_bilinear` → `crates/lightamer-raster/src/interpolation.rs`（新增公开函数，既有 `resample` 族不动）。保留原版权声明与 GPL-3.0-or-later，文件头标注 `Modified for Lightamer`。
- 对照架（只进测试）：新增 7 个逐字片段（`gaussian_types/params/init/blur/blur4c/free/clampf`），全部钉 `0217b5f1d5`；`tools/extract.sh` 新增 `gaussian` 模块 7 行，清单 235 → 242，`--pincheck` 通过。`interpolate_bilinear` 复用既有 `highlights_bilinear.inc`（B3-2c 已登记，不重复抽取）；`fast_guided_filter.h` 不新增登记。
- 依赖：零新增外部 crate。`Cargo.lock` 零变化（raster/oracle 既有依赖内消化；包集合与版本零变化）。
- 验证：系数 24 组 + 通用模糊 10080 组 + 4c 模糊 3150 组 + 就地 24 组 + 双线性 33 组，对对照架全部 `max_abs = 0`（逐位）；线程数 1/2/8/默认四路逐位一致；详见 `.work/gsd/phases/rust-core/waves/B71-REPORT.md`。

## §27 cacorrect 转写与对照（2026-12-03，lane B7-2，append-only）

- 来源：darktable 提交 `0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`（master，2026-12-01），GPL-3.0-or-later，与本项目同变体。
- 转写（产品纯 Rust）：`src/iop/cacorrect.c` 的 CPU 路径（参数/commit/roi 对；`process` 的寻边诊断、逐块二次拟合、`_LinEqSolve` 多项式拟合、校正遍、avoidshift 高斯因子；OpenCL 路径/`legacy_params`/预设/GUI 不转写）→ `crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs`；`src/common/math.h` 的 `median9f` → 同文件内逐字转写。保留原版权声明与 GPL-3.0-or-later，文件头标注 `Modified for Lightamer`。
- 对照架（只进测试）：新增 10 个逐字片段（`cacorrect_types/lineq/process/roi/defaults/commit/pipe/median9/scaled_copy/bayer_pred`），全部钉 `0217b5f1d5`；`tools/extract.sh` 新增 `cacorrect` 模块 10 行，清单 242 → 252，`--pincheck` 通过。`FC`/`mixf`/`sqrf`/`CLAMPF`/cacheline 宽/`max3f` 复用既有 `processed_max`/`demosaic_math`/`gaussian_clampf`/`highlights_simd`（不重复抽取）。
- 依赖：零新增外部 crate。`Cargo.lock` 只更新工作区成员的内部边：`lightamer-iop-geom`（+raster/rayon/serde_json/oracle-dev/testkit-dev）、`lightamer-testkit`（+iop-geom-dev）；包集合与版本零变化。
- 验证：合成网格 640 + 640 + 96 组 + 真瓦片链 16 组对对照架全部 `max_abs = 0`（逐位）；线程数 1/2/8/默认四路逐位一致；流式整幅拒绝；61 MP 计时探针见报告（计划门未达，如实报数）；详见 `.work/gsd/phases/rust-core/waves/B72-REPORT.md`。

## §28 cacorrectrgb 转写与对照（2026-12-04，lane B7-3，append-only）

- 来源：darktable 提交 `0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`（master，2026-12-01），GPL-3.0-or-later，与本项目同变体。
- 转写（产品纯 Rust）：`src/iop/cacorrectrgb.c` 的 CPU 路径（参数/commit；`normalize_manifolds`、`get_manifolds`（含细化遍）、`apply_correction`、`reduce_artifacts`、`reduce_chromatic_aberrations`、`process` 缩放项、`tiling_callback`；OpenCL 路径/预设/GUI 不转写）→ `crates/lightamer-iop-geom/src/modules/cacorrectrgb/mod.rs`；高斯与双线性复用 B7-1 公共件（零新 kernel）。保留原版权声明与 GPL-3.0-or-later，文件头标注 `Modified for Lightamer`。
- 对照架（只进测试）：新增 5 个逐字片段（`cacorrectrgb_types/fcn/process/tiling/defaults`），全部钉 `0217b5f1d5`；`tools/extract.sh` 新增 `cacorrectrgb` 模块 5 行，清单 252 → 257，`--pincheck` 通过。高斯体/对齐分配/通道宏/双线性复用既有 `gaussian_types`/`demosaic_alloc`/`highlights_simd`/`highlights_bilinear`（不重复抽取）；`commit_params` 为胶水等价拷贝（`params_size` 恒为结构体大小，见报告）。
- 依赖：零新增外部 crate。`Cargo.lock` 只更新工作区成员的内部边：`lightamer-cli`（+iop-geom/registry）；包集合与版本零变化。
- 验证：合成 230 组 + 七模块真瓦片链 8 组 + 6 通道双线性 11 组对对照架全部 `max_abs = 0`（逐位）；线程数 1/2/8/默认四路逐位一致；61 MP 计时探针见报告（计划门未达，如实报数）；详见 `.work/gsd/phases/rust-core/waves/B73-REPORT.md`。

## §29 B8-0 新增依赖采用记录：lensfun（代码 + 数据）（2026-12-04，lane B8-0，append-only）

> 本节是 lensfun 的采用记录（§6 只做预登记，不断言钉子原文）。§6 原文不动；凡与钉子原文核对后有出入的结论，以本节为准并在此写明。

### 钉点表

| 项目 | 钉点 |
|---|---|
| 代码 | 子模块 `external/lensfun` = `101c745e847a5de4a1e569a94368ce2027198598`（`v0.3.4` tag，2023-07-12；`.gitmodules` 用 SSH URL `git@github.com:lensfun/lensfun.git`） |
| 代码同源证据 | 实下 `https://github.com/lensfun/lensfun/archive/refs/tags/v0.3.4.tar.gz`，sha256 = `dafb39c0…b6db112`，与 Homebrew 配方 `lensfun.rb:7` 的值逐字相同（`git archive` 同一提交得 `76894cdc…e944e`，不同是预期的：GitHub tarball 与本地归档字节本就不保证相同） |
| 数据 | 同一提交自带的 `data/db/`（55 个 XML + `timestamp.txt` = 56 文件，共 4249590 字节；逐文件 sha256 清单钉在 `crates/lightamer-lensfun/tests/pins.rs`，改一字节即红） |
| 与对照二进制所链库的数据 | **一致**：Homebrew lensfun 0.3.4 所装 `share/lensfun/version_1/` 56 文件与钉子 `data/db/` sha256 逐个相同（预检「Homebrew 那份更新」的说法被证伪；瓶身 `source_modified_time` 1689186244 恰为 `v0.3.4` 提交时间，装后未被更新过） |
| 与对照二进制运行时所读的数据 | **不一致，需塔台定**：对照二进制 `dt-0217b5f1d5` 启动 lens 模块时走 `lfDatabase::Load()`，按 `timestamp.txt` 取三处最新——系统库 `1645386247`（2022-01-21，随 `v0.3.4`）、本机用户更新目录 `1793828953`（2026-07-05）——**实际读的是用户目录那份 2026-07 快照**，比我方钉子新约 4.5 年。`Load()` 源码路径（`libs/lensfun/database.cpp:94-127`）与两处时间戳是内容中性的判定证据；用户目录下仅读了两个 `timestamp.txt` 的整数值（§0 字面许可外，待塔台追认，见 `B80-REPORT.md` §11 P4），快照内容未读。影响：B8-4 的整链门若在含新机身/新镜头的图上跑，对照侧与我方侧的 `find` 结果可能不同——留给塔台定（选项见 `B80-REPORT.md` 风险节） |

### 代码许可证：`LGPL-3.0-only`（§6 的 only 口径经钉子原文确认，无需更正）

- 钉子 `README.md:30-34`：`libs/` 适用 `the terms of the GNU Lesser General Public License, version 3`，全文无 or-later 表述；许可文本在 `docs/lgpl-3.0.txt`（LGPLv3 全文 165 行，仓库根无 `COPYING*`）。
- `libs/lensfun/*.cpp` 源文件头只有 `Copyright (C) 2007 by Andrew Zabolotny` 式版权声明，无 or-later 授权语；全树 `grep "any later version"` 只命中 `libs/getopt/LICENSE`（Windows 专用）与 `libs/regex/*`（仅无系统 `regex.h` 时编入；macOS 有，走不到）——**编进静态库的 13 个 `libs/lensfun/*.cpp`（`ar t` 亲核）零 or-later 授权**。
- `apps/` = GPL-3.0、`tests/`/`tools/` = 公有领域（同 `README.md:39-50`）；三者都不编译（构建只开 `lensfun` 库目标，`BUILD_LENSTOOL/BUILD_TESTS/BUILD_DOC` 全关，python 包与 helper 脚本全关），仅记录。
- 结论：`LGPL-3.0-only`。与 rawspeed 的 or-later 不同（§3），**没有「转 GPL」升级路径可用**：LGPLv3 §2(b) 的 GPL 选项只给「修改过库副本」的情形，而我方子模块原样使用、零修改。

### 数据许可证：`CC-BY-SA-3.0`（§6 的登记成立；Homebrew 元数据写法不取）

- 钉子 `README.md:52-55`：`The lens database is licensed under the Creative Commons Attribution-Share Alike 3.0 license`，`data/` 下 XML 文件本身无许可头（许可是按目录声明的）。
- Homebrew 配方元数据写 `CC-BY-3.0`（少 ShareAlike）——那是 Homebrew 打包侧的 SPDX 表达式，与钉子源码的声明矛盾时**以钉子原文为准**，记 `CC-BY-SA-3.0`。
- 代码与数据是两个许可证：数据以独立文件分发、保留署名与原许可，不并入 GPL 代码（§6 同口径）。

### 合规路径：静态链接 + 整体 GPL-3.0-or-later 分发 + LGPLv3 §4 义务（引用条文原文）

机制（与 rawspeed 的 §3 路径不同——那条依赖 or-later）：未修改的 LGPL-3.0-only 库静态链入 GPL 程序，走 LGPLv3 **§4 Combined Works**。§4 帽句允许 `convey a Combined Work under terms of your choice`（GPL-3.0-or-later 满足「不限制修改与为调试而逆向」的要求），条件是同时做到 (a)–(e)。我方无修改，故 §2(b) 不适用；Rust FFI 是手写声明加不透明指针、未并入头文件内容，§3（头文件材料）不触发（B8-3 对照架若 `#include <lensfun.h>`，那是只进测试、不分发的二进制，无 convey 即无义务）。

义务清单（本批已做标 ✓，分发波 B16 做的标 ◐）：

- ✓ §4(a) 显著声明用了该库且受 LGPL 约束：`NOTICE` 新增 lensfun 条目（代码署名 + 许可、数据署名 + 许可、版本、来源 URL、钉点提交、改动 = 无）。
- ◐ §4(b) 随包附 GPL 与 LGPL 文本：B16 打包时把 `LICENSE`（已有 GPLv3）与 lensfun 的 `docs/lgpl-3.0.txt` 文本随包（`Resources/Licenses/` 惯例，Swift 侧 LENS-01 有先例）。
- ✓ §4(c) 运行时版权显示（若有）：本期无 GUI 版权屏；有之日把 lensfun 版权行列入（B16/UI 波）。
- ✓ §4(d)(0) Minimal Corresponding Source + 可重链接：lensfun 钉住提交的源码经公开子模块可得；Application 侧本就是全开源仓库，用户可自行改库重编——§4(d)(1) 的共享库分支不取。
- ✓ §4(e) Installation Information：GPL §6 本就不要求（非锁定设备上的 User Product），无事可做。
- ✓/◐ 数据：`NOTICE` 给 lensfun contributors 署名 + CC-BY-SA-3.0 声明（✓）；分发时数据文件独立存放、附许可说明（◐ B16 定嵌入还是目录时落实）；快照原样、非演绎，无 share-alike 再许可动作。

### `deny.toml`：不进清单（§1 第 3 条 ③）

lensfun 不是 cargo crate（`Cargo.lock` 无新外部包：只增工作区成员 `lightamer-lensfun` 一节，861 包 = 830 crates.io + 31 工作区），不进 `[licenses] allow` 也不进 `exceptions`，按 §1 第 3 条 ③ 走 §6 预登记 + 本节采用记录。

### 纯 Rust 替换评估结论（§6 留待本波的事项）

2026-12-04 检索 crates.io（`lensfun` / `lens-correction` / `rawlens` / `lensdb` / `optic-distortion` 精确查 + `vignetting` / `lens distortion correction` 关键词查）：唯一像样的候选是 `lensfun` 0.7.0（vdavid/lensfun-rs，2026-04-19 首发，单版本，7093 下载，README 自称三校正 + 读库 + 匹配全覆盖，代码 LGPL-3.0-or-later / 数据 CC-BY-SA-3.0）；`rust-motion-lensdb` 1.1.0（2026-11-23 首发，50 下载）太年轻；其余不相关。**结论：本波保留 C 库**，理由：① 候选 0.x beta、单人单版本、无 crates.io 许可元数据，成熟度不够；② 它自报与 C 版最大差 4.9e-4 像素——非逐位，过不了我方对照门；③ 换路线是用户级决策，lane 不擅自换。复评留待 B8 收口后（见 `B80-REPORT.md`）。

### 自建库对 Homebrew 那份的逐位比对结论

同一份数据库文件、同一镜头（Canon RF 50mm F1.8 STM，三校正齐全）+ 机身（Canon EOS R5），3 组焦距/光圈/距离 ×（64×64 网格 + 4 角块）× 三面 + 8 组匹配计数：**编译器默认旗标的重编与 Homebrew dylib 全逐位相同**（几何 3×8704 点、TCA 3×26112 点、暗角 3×65536 字节、匹配计数 243/38/74/119/0 与 5/22/0 全等）——证明自建构建与 Homebrew 同源同行为；现行 `-ffp-contract=off -fno-fast-math` 构建仅在几何面有 ~1.24% 点差（108/8704，max_abs 2.403e-4，max_rel 4.902e-3），TCA/暗角/匹配仍逐位相同，差值确定性复现。采用严格旗标（仓库一贯口径；B8-4 对照架链同一静态库，自洽），几何面门按实测包络有界断言（见 `crates/lightamer-lensfun/tests/probe.rs`）。数值全表见 `B80-REPORT.md`。

### C API 够用性边界（B8-4 输入；本批不停工的理由）

实读 `lens.cc`（`0217b5f1d5`）：0.3.4 分支下它用 C++ 类（`new lfDatabase`/`->Load()`/`new lfModifier`/`->Initialize()` 九参）+ 仅有的三个 C 函数（`lf_db_find_lenses_hd`、`lf_mlstr_get`、`lf_free`）。像素路所需的 C 等价物**全有**（`lf_db_new/load_directory/find_*`、`lf_modifier_new/initialize/apply_*` 签名逐一核对，见 `B80-REPORT.md` 的 API 清单）：建库座位与探针不需要 C++ 胶水。但有两个像素路字段读没有 C 取值函数：`cam[0]->CropFactor`（`commit_params` 定 `d->crop`）与 `d->lens->Type`（`do_nan_checks` 短路）；显示名（Maker/Model）同样无取值函数。处置留给塔台定（机器生成布局绑定 / C-only 迂回 / 豁免），B8-4 开工前必须有结论——本批座位本身不受影响，故按 §0 第 2 条「不停工、报告写明」执行（未写任何 C++ 胶水）。

### 例外批准

按 §1 第 4 条「例外由用户批」：本节结论（采用 LGPL-3.0-only 库静态链入 + CC-BY-SA-3.0 数据快照）**待用户过目**；lane 未动 issue #32，由塔台代记。

### 补遗（B8-0b，2026-12-04）

① 构建旗标改编译器默认：B8-0 的 `-ffp-contract=off -fno-fast-math` 已撤（`crates/lightamer-lensfun/build.rs` 不再传任何浮点旗标，与 Homebrew 配方、rawspeed 座位同口径）。理由：对照二进制链的是 Homebrew 默认旗标编出的 dylib，自建库须与它逐位；代价是数值可能随编译器版本的乘加融合选择而变（本仓库不做可复现构建，不做跨机器逐位承诺）。重编后全矩阵探针：几何 3×8704 点、TCA 3×26112 点、暗角 3×65536 字节、匹配计数 8 组、鱼眼 8×8 块——**四面全部 0 差**，`tests/probe.rs` 的几何包络断言已删，改为逐位断言。`NOTICE` 的旗标半句已同步更正。

② 公开结构体字段只读镜像：`lfMount`/`lfCamera`/`lfLens` 由不透明改为手写 `#[repr(C)]` Rust 声明（FFI 声明，与既有 `unsafe extern "C"` 块同类，不是 C 源码；零新增 Cargo 依赖，`Cargo.lock` 包集合不变）。`lfDatabase`/`lfModifier` 保持不透明；校准数组指针只作占位、不读内容；无任何写字段方法。取值集合按 `lens.cc @ 0217b5f1d5` 非 GUI 路径实读登记（详见 `B80b-REPORT.md` 字段登记表）：机身 `maker`/`model`（经 `lf_mlstr_get`，与 `lens.cc` 同一调用）/`mount`/`crop_factor`，镜头 `maker`/`model`/`lens_type`（`lfLensType` 同族，超族值 → `Unknown`）/`min_focal`/`min_aperture`/`has_tca_calibration`（`CalibTCA` 非空检查，内容不读）。两道常跑守卫：表头顺序守卫（解析 `lensfun.h.in` 三结构体 `#ifdef __cplusplus` 前的公开成员序列，类型 + 名字 + 顺序逐一相等；`size_of` 16/40/120 + 全字段偏移断言）与已知值数据测试（钉子 `data/db` 实测值先打印后钉）。§4 合规路径不变：Rust 侧仍是手写声明加只读封装，未并入上游代码；§3（头文件材料）仍不触发。

③ 对照数据口径裁决（塔台，2026-12-04）：钉子不变（代码 `101c745e` + 其自带 `data/db`）。基线对照二进制默认读 glib 用户数据目录下的更新快照（`lfDatabase::Load()` 按 `timestamp.txt` 取最新，比钉子新）；隐藏用户更新目录后它回落到 Homebrew 自带的 `/opt/homebrew/opt/lensfun/share/lensfun/version_1/`，该目录与钉子 `data/db` 56 文件 sha256 全等（塔台复核）。规则：**今后凡启动基线对照二进制且链上含 `lens` 的门，必须设 `XDG_DATA_HOME=<空临时目录>`**（由 B8-3 落地并做行为验证）。本批只落前置检查与文档：`tests/pins.rs::homebrew_baked_database_matches_pin`（常跑；文件名集合与逐文件 sha256 等于 `DB_MANIFEST`，不等即红并写明后果；目录不存在则 SKIP）+ 可执行表述见 `docs/ORACLE-BASELINE.md` §8。

④ P4 追认：塔台原话——lane 读用户更新目录两个 `timestamp.txt` 整数属任务书字面许可之外，内容是 lensfun 公共数据库的时间戳、无个人信息，追认并登记。

## §30 B8-1 EXIF 事实转写与按图默认值钩子（2026-12-04，lane B8-1，append-only）

- 来源：darktable 提交 `0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`（master，2026-12-01），GPL-3.0-or-later，与本项目同变体。
- 转写（产品纯 Rust）：`src/common/exif.cc` 的可读分支（光圈 `FNumber→ApertureValue` APEX `:2277-2285`、焦距 `:2325-2332`、曝光补偿原值 `:2271-2274`、DNG 双基线求和与 ±10 钳 `:1075-1098`、35mm 比 `:2333-2338`、焦平面对角线 `:2342-2420` 与 1.0/2.0 吸附 `:2416-2417`、Make/Model 去尾空格 `:2179-2221`、LensModel 与 RF/NIKKOR/Sigma 三整形 `:2736-2774`、标准 `SubjectDistance` `:2551`）→ `crates/lightamer-decode/src/facts.rs`（纯函数）+ `exif.rs`（抽取层）；makernote 分支（对焦 5 组 `:2472-2560`、高光 8 分支 `:1947-2083`、Olympus 对角线 `:2423`、Canon 四元焦距）公式照抄、抽取恒喂 `None` 落上游缺省值（逐条登记见报告）；七行 `dt_cropfactors[]`（`:92-115`）逐字携带为数据。`reload_defaults` 机制（`imageop.c:1552-1575`）转写为 `IopModule::image_defaults` 纯函数钩子（`lightamer-iop-traits`）。保留原版权声明与 GPL-3.0-or-later。
- 对照架：本批零新增片段（`extract.sh` 清单不动，`--pincheck` 照过）。
- 依赖：零新增外部 crate。`Cargo.lock` 只允许工作区内部边调整（以收口核对为准）。
- 验证：CC0 五样张实读表（值先打印、再经 `exiv2`/`mdls` 独立源交叉核对后钉住）+ 纯函数合成夹具（裁剪三腿/吸附两例/对焦六式/高光全表/基线钳制/整形七例）+ 缓存键逐字段翻转；`temperature` 钩子接线由 `develop_gate` 逐字节门覆盖；详见 `.work/gsd/phases/rust-core/waves/B81-REPORT.md`。

## §31 B8-2 exposure 转写与整幅统计设施（2026-12-04，lane B8-2，append-only）

- 来源：darktable 提交 `0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`（master，2026-12-01），GPL-3.0-or-later，与本项目同变体。
- 转写（产品纯 Rust）：`src/iop/exposure.c`（手动曝光 + 自动去闪烁 + 黑电平 + 双补偿开关：`reload_defaults` `:346-384`、`_deflicker_prepare_histogram` `:387-424`、`_raw_to_ev` `:428-441`、`_compute_deflicker_correction` `:443-475`、`_black_and_scale` `:480-486`、`_process_common_setup` `:488-518`、`process` `:550-575`、双偏置与补偿 `:578-638`、`commit_params` `:651-683`；OpenCL/`legacy_params`/预设/GUI 不转写）→ `crates/lightamer-iop-display/src/modules/exposure/mod.rs`；`src/common/histogram.c` 的 RAW 臂（`_bin_raw` `:54-70`、`_hist_worker` `:164-199` 行循环与像素计数）→ `crates/lightamer-raster/src/histogram.rs`（`histogram_raw`，串行等价于上游 OpenMP 行归约）。`dsc.rawprepare` 发布（`rawprepare.c:293-303`）转写为 `commit` 内 `PipeState.sensor_levels` 发布（一行追加）；`dt_dev_pixelpipe_linear_t`（`pixelpipe_hb.h:74-80`）转写为 `PipeState.linear_pass`。保留原版权声明与 GPL-3.0-or-later。
- 对照架：`extract.sh` 增 `exposure` 模块 15 行（清单 257→272，`--pincheck` 照过）；测试专用桩（mipmap 缓存/两判定/GUI 不可达桩）与 `exposure_tu.c`（A-28 测试专用，不进产品）。
- 依赖：零新增外部 crate。`Cargo.lock` 只允许工作区内部边调整（以收口核对为准）。
- 验证：手动 8 工况 + 栅格 1 工况（像素/线性记录/processed_maximum 逐位）+ 合成去闪烁 3 百分位 + 裁剪矩形映射 + 双关闭腿 + DNG/61MP ARW 整幅 65536 桶逐桶 + 默认值 4 一致面（逐位）与 3 接受偏差面（钉住）+ 流式对整幅逐位（真模块经管线两入口）；详见 `.work/gsd/phases/rust-core/waves/B82-REPORT.md`。

## §32 B8-3 lens 对照架（Lensfun 路径 + 手动暗角，无产品转写）（2026-12-04，lane B8-3，append-only）

- 来源：darktable 提交 `0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`（master，2026-12-01），GPL-3.0-or-later，与本项目同变体。
- 转写：无（本批不对照架之外写任何产品代码；`lens` 桩不动，供 B8-4 逐位对照转写）。
- 对照架：`extract.sh` 增 `lens` 模块 24 行 + `interpolation` 追加 1 行（清单 272→297，`--pincheck` 照过）：`src/iop/lens.cc` 的类型/辅助函数 22 段（Lensfun 路径 + 手动暗角三段 + 派发五段 + 生命四件 + sanitize + 非 GUI 默认值；内嵌元数据路径/OpenCL/`legacy_params`/GUI 不抽，TU 内 7 个只中止桩）+ `src/common/interpolation.c:502-574`（`dt_interpolation_compute_sample`）+ `src/common/math.h:184-207`（`hypotf_refined`）+ `src/common/utility.c:359-363`（`dt_strlcpy_to_fixed`）；`csrc/lens_tu.cpp`（C++17，链自建 lensfun 静态库与钉子数据；A-28 测试专用，不进产品）+ 测试专用桩（8 EXIF 字段/`global_data`/真 `plugin_threadsafe` 锁/`GtkBox`/显示掩码类型/`dt_get_debug_wtime` 零桩）。
- 依赖：零新增外部 crate。`Cargo.lock` 只允许工作区内部边调整（以收口核对为准）。
- 验证：钉子库形态（948 机身/1304 镜头/49 卡口 + R5/7RM5 命中、X2D 缺席）+ sanitize 9 串 + CC0 五机身默认值表（逐字 `reload_defaults` 十结果钉住）+ 单色/内嵌分支腿 + 一体机重查腿 + 提交探针（方法/去 TCA 旗/hash/三暗角/命中/光学五件/NaN/TCA 覆盖/mods/autoscale）+ 未设置腿 + 三校正各开各关/inverse/scale/几何目标/TCA 覆盖像素哈希与探针 + 鱼眼/一体机运行 + 仅暗角三档 + Lensfun+暗角 + 几何（ROI/分块/正反点集/蒙版）+ 失配旁路逐字节 + 双跑逐位 + 边角拒绝 + XDG 隔离（marker 阳性对照）；详见 `.work/gsd/phases/rust-core/waves/B83-REPORT.md`。

## §33 B8-4a lens 模块转写（Lensfun 路径 + 手动暗角 + 派发）（2026-12-04，lane B8-4a，append-only）

- 来源：darktable 提交 `0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`（master，2026-12-01），GPL-3.0-or-later，与本项目同变体。
- 转写（产品纯 Rust）：`src/iop/lens.cc`（Lensfun 路径：`_get_modifier`、哑件自动缩放、网格七函数、CPU 主处理、modroi/tiling/distort 调用点、`_commit_params_lf`；手动暗角三件；`process` 派发；`_get_method` + `commit_params`；`_lens_sanitize`；`reload_defaults` 非 GUI 段；内嵌元数据路径/OpenCL/`legacy_params`/GUI 不转写）→ `crates/lightamer-iop-geom/src/modules/lens/`（`mod.rs` 描述子/提交件/trait 实现 + `params.rs` 参数与默认值 + `grid.rs` 采样网格 + `vignette.rs` 样条 + `db.rs` 句柄解析，经 `lightamer-lensfun` 座位调用外部 lensfun 库）；`src/common/interpolation.c:502-574`（单通道 `dt_interpolation_compute_sample`，复用已转写的 taps/upsampling/mirror 件）→ `crates/lightamer-raster/src/interpolation.rs`（`compute_sample`）；`src/common/math.h` 的 `mixf`（早退 + `fmaf`，以对照架 `mixf.inc` 为准）→ 网格行插值。座位只增：镜头拷贝/TCA 标定池/`lfLensCalibTCA` 镜像/显式 `sflags` 查找/owned 桥/modifier `Sync`（并发仅四 const 腿）/暗角取样器；句柄默认源唯一为环境变量 `LIGHTAMER_LENSFUN_DB`（无库恒等 + typed notice；产品无默认搜索路径）。
- 对照架：零触碰（`extract.sh` 17 模块 `--check` + `--pincheck` 全绿；B8-3 边界即门面）。
- 依赖：零新增外部 crate。`Cargo.lock` 仅增一条工作区内部边（`lightamer-iop-geom → lightamer-lensfun`，`xtask/src/layers.rs` 层内链同步登记）。
- 验证：CC0 五机身默认值 + 单色/R1/一体机/sanitize 九串逐位 + 提交探针全字段（方法/去 TCA/暗角三件/双命中/光学四件/几何/NaN/TCA/mods/autoscale，含 unset 反馈腿/内嵌回落/越界 99）+ B83 §6 像素全表逐位（三校正各开各关/inverse/scale/几何目标/TCA 覆盖/鱼眼 step-1/一体机/仅暗角四档/Lensfun+暗角/99）+ 失配与无库恒等及 notice + ROI/tiling 全幅与子框 + 确定性双跑 + 顺序邻接 + 产品二进制链接门（CLI 集成测试，X-T5 真标定对）+ X-T5 整幅计时探针（`#[ignore]`）；详见 `.work/gsd/phases/rust-core/waves/B84a-REPORT.md`。

## §34 B8-4b 管线 roi 分块转写与对照架（2026-12-05，lane B8-4b，append-only）

- 来源：darktable 提交 `0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`（master，2026-12-01），GPL-3.0-or-later，与本项目同变体。
- 转写（产品纯 Rust）：`src/develop/tiling.c` 的 roi 变体（`_default_process_tiling_roi`、`_fit_output_to_input_roi`、`_nm_fit_output_to_input_roi`、`_align_up/_align_down/_align_close`、`_nm_fitness`、`_simplex`）→ `crates/lightamer-pipeline/src/tiling.rs`（`decide_roi` + 私有拟合/simplex；`decide` ptp 保持原样）；派发与默认 overlap 4 在 `render.rs` / `lightamer-iop-traits`。
- 对照架：`extract.sh` 增 `tiling` 模块 11 行（清单 296→307，`--pincheck` 照过）：`src/develop/tiling.c` 十段（RESERVE、三对齐、MAX_TILES、`_nm_fitness`+Hutt+simplex、`_nm_fit`、`_fit`、ptp、roi、派发、默认回调）+ `src/develop/format.c:22-40`；`csrc/tiling_tu.c`（C11，测试专用）与 `csrc/lens_tu.cpp` 追加 `oracle_lens_tiling_run`。Hutt 的 nmsimplex.c 版权与许可声明按上游原文进入 NOTICE 与 `tiling.rs` 注释。
- 依赖：零新增外部 crate。`Cargo.lock` 只增工作区内部 dev 边（pipeline → iop-geom/lensfun/oracle）。
- 验证：对照架 vs 产品四字段瓦片方案（多组 ROI/预算/重叠/对齐）、位置 fake 与 lens 真模块像素逐位、默认回调 overlap 4、无增益/块数超限/拟合失败三条回落、Nelder-Mead 进入与 1001 轮失败、产品 ptp 回归；详见 `.work/gsd/phases/rust-core/waves/B84b-REPORT.md`。

## §35 UP3-1 基线对照二进制换钉 `932be3daa`（2026-12-14，lane UP3-1，append-only）

- 来源：darktable 提交 `932be3daa01f0d1bb765bcf2bb868acfcb995fb7`（master，2026-12-13，`nightly-45-g932be3daa`），GPL-3.0-or-later，与本项目同变体；rawspeed 子模块 `0247e2382cabbb3bb3f74b482e208e027a6c41b8`（develop）。
- 本地安装前缀 `<spike>/oracle/dt-932be3daa`（自建 `darktable-cli`，Release 配方同 UP2-b，唯一偏离 `-Wno-unused-function`）；只在本机当开发对照工具，不进产物、不分发。
- `Cargo.lock` 零变动；`Scripts/oracle.lock`、`Scripts/oracle.sh` 与 `NOTICE` 零改动。
