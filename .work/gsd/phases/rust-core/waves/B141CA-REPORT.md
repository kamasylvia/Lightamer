# B14-1c-aR 报告（蒙版组七算子 + 组反转 + 组不透明度）

## 0 摘要

- 时间盒：130 分钟，从 2026-12-10 19:49 起算；收尾 2026-12-10 20:53（约 64 分钟墙钟，含设计评审交接核对、自审与全套）。
- 提交（本实例；基线钉子 `1de51aa4` 不属于本实例）：
  - `f6d4dd8d` test(oracle): carry the flexi group fold operators verbatim
  - `b6041506` feat(blend): fold mask members with the flexi group's seven operators
  - `1c5edf3c` test(pipeline): gate the mask group operators against the verbatim loop
  - `0dba8473` refactor(blend): keep the group member count and fix review minors
- 对照架计数（新值）：
  - `CI=1 cargo xtask check-oracle-symbols`：`470` → `491`（3 archives，无重复符号）。
  - `tools/extract.sh --pins`：总计 `441`（dt 440 + rawspeed 1），`mask` 模块 `41` → `52` 行；manifest 总数守卫 `430` → `441`。
  - `tools/extract.sh mask --check`：52 行全 OK；`--pincheck`：`PINCHECK OK: all dt fragments at 0217b5f1d5`。
- 测试读数（本批相关，最后一次编辑之后）：
  - `lightamer-blend` 单元：**35 passed / 0 failed**（基线 27，新 8）。
  - `lightamer-pipeline --test mask_oracle`：**25 passed / 0 failed**（基线 20，新 5）。
  - `lightamer-history` 的两个钉子（`1de51aa4`）：保持绿。
- 全套读数（最后一次编辑之后）：`CI=1 Scripts/rust-test.sh` → **1574 passed / 0 failed / 63 ignored**，`rust-test: clippy OK`，exit 0。基线 1559 + 本批 15（blend +8、mask_oracle +5、`1de51aa4` 钉子 +2）。

### 续做：接手时的树状态与对半成品的核对

- 接手树：HEAD `1de51aa4`；未提交改动 3 个文件（`crates/lightamer-oracle/{build.rs,src/lib.rs}` + `tools/extract.sh`），未跟踪新文件 13 个（`csrc/mask_group_tu.c`、`upstream/mask_group_*.inc` 九件、`upstream/mask_image_{fill,invert,mul_const}.inc` 三件）。设计评审日志已在（首行 `GO`），钉子提交已在。
- 半成品的核对与修改（**未推倒重来**）：
  1. `src/lib.rs` 的 `probe_mask_fold_first` 有语法级残骸（`if … { && false {`），`probe_mask_fill/_invert/_mul_const/_fold_first` 把 `usize` 与 `Result` 直接比较（类型不成立）→ 全部改成 `checked_mul(...).ok_or(...)?` + `!= pixels` 的既有写法；长度错误消息沿用同族。
  2. `#[expect(unsafe_code)]` 原先挂在七个**不含 unsafe 块**的 per-op 包装上（未满足的 expectation 会在 `-D warnings` 下变红），而真正含 unsafe 的私有 helper `probe_mask_combine` 与 `probe_mask_both_positive` 没挂 → 移到实际位置。
  3. `check-oracle-symbols` 报 `_dt_iop_image_fill` 重复定义（新 TU 第二次编译了 `imagebuf.c:273-313`，而 `highlights_tu.c` 已按同一钉版带 `upstream/highlights_fill.inc`，两文件逐字节相同）→ 删掉重复片段行（manifest/build.rs/`upstream/mask_image_fill.inc`），TU 改为 `extern` 声明并链接 `highlights_tu.c` 的定义；总数守卫 `442` → **`441`**（430 + 11，不是 +12）。
  4. 对上：`extract.sh mask --check`、`--pincheck`、`check-oracle-symbols`、`cargo check` 均过；行尾实读见 §2.4。
- 未改动钉子提交（`settings.rs` + `mask_oracle.rs` 的两个钉子）。

## 1 偏差（源码与任务书不符处）

1. **`MaskSpec { shapes }` 结构体字面量不存在**：任务书预计 `mask_oracle.rs`、`history/src/settings.rs`、`pipeline/src/cache.rs` 各有字面量需要补字段；实读三处（以及全仓 `grep "MaskSpec {"`）全部走 `MaskSpec::new(...)`。因此这三个文件里除任务书允许的「测试模块追加」外**零改动**（`settings.rs` / `cache.rs` 本轮一次都没碰）。
2. **`dt_iop_image_fill` 片段已在册**：任务书把 `imagebuf.c:273-313` 算作本批新片段；实读 `highlights_fill.inc` 就是同一钉版的同一段（逐字节相同）。再抽一次会重复定义全局符号，故本批只新增 11 个片段（manifest 430 → 441），不是 12 个（→442）。
3. **exclusion 换序不会不同**：任务书要求 difference 与 exclusion 各加「成员顺序颠倒 → 断言不同」；设计评审 I6 已裁定 exclusion 对两成员交换律成立（同值），实现与门按 I6 办：difference 断言不同，exclusion 断言**逐位相同**并把交换律写进测试注释。
4. **非平凡性断言的措辞**：任务书写「结果里既有 0 也有 1」；对 minimum（向种子 1.0 收拢）与 `group_opacity = 0.7`（上限 0.7）的用例字面不可达。门里改为「≥3 个不同位型 + 至少一个严格落在 (0,1) 的样本 + 设置确实改变了平面」，理由写进 `assert_nontrivial` 的文档注释。
5. **JSON 键在场门的位置**：`lightamer-blend` 没有 `serde_json` 开发依赖且本批冻结 `Cargo.toml`，所以「缺省不写键 / 非缺省写键」的门放在 `mask_oracle.rs`（与 `1de51aa4` 的钉子同一理由）；`mask.rs` 只钉 hash。
6. `mask.rs` 顶部的模块文档原写「folded with the default maximum operator」，已改成七算子（行号引用同步改到钉版）。

## 2 设计

### 2.1 `hash64` 字节流（身份的一部分，顺序写死）

成员区逐字节不变：`len(u64 LE)` → 每成员 `shape tag(u8)`、`opacity bits`、`invert(u8)`、`Shape::for_each_float` 各浮点位、变体布尔（gradient `linear` / ellipse `proportional`）、path 的节点数与各节点 `state`。成员之后**只在非缺省时**追加：

| 条件 | 字节 |
|---|---|
| `operator != Maximum` | `0x10`，再 `operator.tag()`（0..6） |
| `invert_output` | `0x11` |
| `group_opacity` 位 ≠ `1.0f32` 位 | `0x12`，再 opacity 的 `to_bits().to_le_bytes()` |

标签 `0x10/0x11/0x12` 与形状 tag（0-3）不撞；缺省规格连标签都不折，所以 `five_member_snapshot_hash_is_pinned`、`old_circle_snapshot_hash_is_pinned`、`ellipse_snapshot_hash_is_pinned`、`path_member_hash_pins_nodes_and_states` 与 history 的 `canonical_json` 钉子全部保持原值（实测绿）。

### 2.2 `rasterize` 对上游行号（`src/develop/masks/group.c`，钉版 `0217b5f1d5`）

| 我方 | 上游 |
|---|---|
| `first_in_place = operator.first_in_place()`（maximum / difference） | `:1048-1050` |
| `out.fill(seeds_one ? 1.0 : 0.0)` | `:1049-1050` |
| `in_place = first_in_place && folded == 0` | `:1061` |
| scratch 仅在首个非就地成员时分配 | `:1062-1067` |
| 非就地成员先 `plane.fill(0.0)` 再画 | `:1095-1096` |
| 就地 → `fold_shape`（`MAX(0, mask)`） | `:1137-1138`（`_fold_first_maximum :967-991`） |
| 其余 → `fold_into`：minimum / screen / product / sum / difference / exclusion / maximum | `:1139-1153` |
| 成员级 `mask = opacity * (inverted ? 1 - new : new)`；`both_positive` → 0.0/1.0 | `:643-785`、`:905-964` |
| 组反转 `1 - x` | `:1187-1188` |
| 组不透明度 `*= group_opacity`（在位比较用 `to_bits`，等价 C 的 `!= 1.0f`） | `:1195-1196` |
| 空组填 1.0 的兜底**不实现**，类型化为不可达（`counted == 0` → `MaskInvalid`） | `:1165-1173` |

- `member_counts`：`nb_members` 的成员种类谓词（`group.c:1161`）。`dt_masks_parametric_is_noop`（`parametric.c:62-77`）对任何非 parametric 类型恒假，因此本形态恒真；parametric 分支随 B14-1c-c 替换函数体。
- `min_c`/`max_c` 是严格比较三目（相等取第二参数），全模块没有 `f32::min/max`；screen 手写 `d + mask - d * mask`，无 `mul_add`；对照架侧沿用 `-ffp-contract=off -fno-fast-math`（`build.rs:516-517`）。
- serde：`operator` 缺省 `maximum`、`invert_output` 缺省 `false`、`group_opacity` 缺省 `1.0`，三者 `skip_serializing_if` 与 hash 的非缺省条件同构（I3）；字段声明在 `shapes` 之后。

### 2.3 extent 通道不转写的理由

`_fold_extent`（`group.c:818-888`）只在成员**不反转**、不精修、且形状声明 extent 时走；矩形外成员恒为 0。各臂与整幅版逐位相同：clear 臂（first/minimum/product 先清零矩形）在整幅式里分别由 `MAX(0,·)`、`MIN(MAX(1,0),MAX(0,0))=0`、`1*0=0` 得到；maximum/difference 只写 `[y0,y1)`，行外保持原值，正是整幅版 `MAX(buffer,0)` / `*= (1-0)` 的结果；screen/sum/exclusion 走 `_EXTENT_NONE`。Rust 侧始终整幅折叠，1c-b 的 22 MP 门对真实基线（走 extent）验证等价。

## 3 门清单

### 3.1 新单元门（`crates/lightamer-blend/src/mask.rs`）

| 测试 | 钉什么 |
|---|---|
| `full_cover_members_are_exactly_one` | 满覆盖圆的 raw 值逐位 1.0（下面所有手算的前提） |
| `operators_fold_two_full_members_by_hand` | 七算子在 a=0.8 / b=0.5 上的手算值（0.8/0.5/0.4/0.9/1.0/0.4/0.4），f32 同序写出 |
| `sum_only_differs_from_union_below_full_opacity` | 同一对成员 sum=1.0 vs union=0.8；两个 1.0 时两者相同 |
| `inverted_member_mask_zeroes_a_difference` | 第二成员反转 → mask 0 → difference 回到 0.8 |
| `output_invert_precedes_group_opacity` | 0.7*(1−0.4)=0.42；顺序反转的 0.72 可区分 |
| `single_member_seeds_reproduce_the_member_mask` | 七算子单成员都等于成员 mask（min/product 种子 1.0 起作用） |
| `validate_and_non_finite_cover_group_opacity` | 0..1 与有限性门 + `has_non_finite` 只在 NaN/∞ 为真 |
| `group_settings_move_the_hash` | 三个设置各自移键；非缺省三元组 hash 钉值 `0xe47b2e100d4a59b2` |

### 3.2 新规格门（`crates/lightamer-pipeline/tests/mask_oracle.rs`，纯追加）

| 测试 | 钉什么 |
|---|---|
| `group_operators_match_the_oracle_loop` | 7 算子 × {2,3 成员} × {缺省, 反转+0.7}，驱动函数逐行照 `:1001-1199` 经探针重放，逐位相等；每例非平凡性 + 设置确有影响 |
| `difference_and_exclusion_put_the_first_member_first` | difference 换序不同（首成员为基底）；exclusion 两成员换序逐位相同（交换律，I6） |
| `combine_probes_match_hand_computed_values` | 七算子探针的手算直门，inverted 两臂 × opacity 0/0.5/1，外加 `_fold_first_maximum` |
| `image_helpers_match_hand_computed_values` | fill/invert/mul_const 与长度守卫 |
| `group_fields_serialize_only_when_non_default` | 缺省 JSON 不含三键；非缺省含 `"operator":"screen"` 等并可读回 |

该文件相对 `1de51aa4` **零删除行**（`git diff --numstat` = 447/0）。

### 3.3 改坏自查表（每项改→跑→`git checkout --` 还原）

| # | 改坏 | blend 单元 | mask_oracle | 说明 |
|---|---|---|---|---|
| ① | minimum/product 种子写 0.0 | 红（3） | 红（1） | 手算 + 驱动都抓 |
| ② | sum 折成 maximum | 红（2） | 红（1） | |
| ③ | exclusion 丢掉 `neg * MAX(...)` | 红（2） | 红（2） | |
| ④ | 组不透明度挪到反转之前 | 红（1，`output_invert_precedes_group_opacity`） | 红（1，驱动） | 第一次脚本里该 mutation 的正则未命中（假绿），单独重跑确认 |
| ⑤ | difference 首成员改走 scratch + maximum | 绿 | 绿 | **预判不红**：`_fold_first_maximum` ≡ 零种子 + `MAX`，两条路逐位相同；等价回归，不是规格证据 |
| ⑥ | `min_c` 换 `f32::min` | 绿 | 绿 | 门里没有相等操作数（±0 / NaN）样本；`f32::min` 只在相等/NaN 时与严格三目分叉，本批域不触及 |
| ⑦ | `hash64` 去掉算子折叠 | 红（1，hash 钉值/移键） | 绿（该文件不钉 hash） | |
| ⑧ | `operator` 去掉 `skip_serializing_if` | 绿 | 红（3：五成员钉子 + path 钉子 + 新 JSON 门） | |

## 4 评审

- 设计评审（上一条实例，`waves/B141CA-design-review.log`，首行 `GO`，I1-I10）逐条处置：
  - I1 就地谓词：`in_place = first_in_place && folded == 0`，difference 首成员走就地 `_fold_first_maximum`；§2.2 表贴了 `:1061` 对照。
  - I2 extent：§2.3 贴了 `:818-888` 的逐臂对照，不只写「注记相同」。
  - I3 serde/hash 同构：§2.1 标签表 + `is_default_operator`/`is_false`/`is_unit_opacity` 与 hash 条件逐条同构；折入点在成员之后、顺序写死文档。
  - I4：`has_non_finite` 纳入 `group_opacity`（有单测）。
  - I5：per-op 七探针，零枚举分发、零新依赖、零 `Cargo.toml` 变化。
  - I6：手算门含单成员七算子与双成员七算子；矩阵含三成员。
  - I7：没有添加「就地 vs scratch+maximum」的等价断言（它不构成规格证据）；difference 拆臂由 D4 驱动区分（`difference_and_exclusion_put_the_first_member_first`）。
  - I8：严格 `min_c`/`max_c`、无 `mul_add`、`both_positive` 0.0/1.0。
  - I9：守卫 441（含 fill 去重的说明）、`--check`/`--pincheck` 过、八处函数尾行实读全是 `}`。
  - I10：空组兜底只在文档与类型化错误里提到；`member_counts` 谓词为 B14-1c-c 留一处替换点。
- 自审（omp 实例，`waves/B141CA-review.log`，评审实例自己写）：`PASS / 0 error + 4 minor`。四条 minor 全部处置（本批收尾提交）：
  1. `seeds_one` 的文档把「种子 1.0」与「就地折叠」写成了同一件事（两者互斥的否定关系）→ 改为分开表述，就地折叠指向 `first_in_place`。
  2. 单元测试名 `inverted_member_mask_zeroes_a_difference` 与断言相反（结果是 0.8 保持不变）→ 改名 `inverted_member_contributes_nothing_to_a_difference`。
  3. `crates/lightamer-blend/README.md` 现状行缺 B14-1c 且「产品接入尚未做」过时 → 补齐七算子/组反转/组不透明度，并把产品接入改成实读（pipeline `render.rs` 已走 `mask::rasterize`）。
  4. 工作树 WIP 的 `member_counts` 文档缺反引号（`clippy::doc_markdown`）→ 补反引号，clippy 复跑干净。
- 评审实测：blend 35/0、mask_oracle 25/0、`cargo check --workspace --all-targets` 无 warning、`fmt --check` 0、`xtask layers` OK、`check-oracle-symbols` 491 无重复、`mask --check` 52/52 + `--pincheck` OK（441）、I1-I10 逐条落实；未跑全套与 22 MP（留给塔台/下一 lane）。

## 5 技能偏差（技能建议 X，本仓 Y，按 Y）

- `ohmyrust audit`（只读，经分发器）报 **0 error / 10 warning**，全部是 `RAW_BOOL_PARAM`（七个 combine + `fold_shape`/`fold_into` 的 `invert: bool`）。不改：该 bool 是上游 `inverted` 参数的逐字形参（`dt_masks_combine_*(..., const int inverted)`），换成枚举会在每个折叠点加一层翻译且与 C 签名脱节；本仓既有折叠函数同款。
- `rust-best-practices` 的「一测一断言」「类型状态」「`thiserror`」不采纳（本仓已有裁决）。
- clippy `float_cmp`：组不透明度比较用 `to_bits`（与 C `!= 1.0f` 在 `validate` 域内等价，也与 hash 同拼写）；serde 谓词的 `trivially_copy_pass_by_ref` 用 `#[expect(...,)]` + 注释（签名是 serde 的）。
- 无工具被安全钩子拦截。

## 6 遗留

- **这条规格门证不到循环结构**：`oracle_group_plane` 是测试里照上游循环手写的第二份转写；若驱动与实现把种子 / 就地 / 收尾次序错成同一个样子，门不会红。结构的另一条腿是 `mask.rs` 的手算单元门（期望值不经过任何循环，但只覆盖「全 1.0 成员」的算术）。两腿都绿仍不能替代 1c-b 的 22 MP 真图门对基线二进制的逐位比较。
- 交给 **B14-1c-b**：XMP 侧把 `operator` 写成 marker `state` 的对应位、`invert_output` 写 `OP_INVERT`、`group_opacity` 写进 marker 记录；手写十六进制 golden；22 MP 整链门（含 extent 通道的真实路径）；演示脚本。
- 交给 **B14-1c-c**：parametric 成员的 `member_counts` 实体（`dt_masks_parametric_is_noop`）与引导图入口。
- `difference` 的首成员就地与 scratch+maximum 逐位等价，属实现内部等价，未加断言（I7）。
- 三成员矩阵与换序用例按取舍次序在时间盒内完成（未砍）。
