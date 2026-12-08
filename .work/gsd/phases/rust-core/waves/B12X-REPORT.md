# B12X-REPORT: five small items (Q1–Q5)

Lane: B12X. Timebox 2h from 2026-12-08 15:23 CST. Done 2026-12-08 ~16:2x CST, inside the box. Base: `CI=1 Scripts/rust-test.sh` = 1429 / 0 / 48 (tower, 2026-12-08).

结论: five items done, 5 commits, `refs #32`. Full gates green: build 0 warnings; suite 1432 / 0 / 49; doc clean; 5 xtasks OK; deny 4 OK (yanked warnings untouched per sheet); budget PASS; session-demo ALL GREEN. Design review GO / 2 issue (both minor, both folded into tests). Self-review PASS / 0 error + 1 minor (the minor = this report's placeholders, now filled).

## Design (Q1 + Q5; design review first, GO then implement)

### Q1: `session verify` exits nonzero on error-severity findings

Fact: `run_one_line` returns `Ok((id, outcome))` with `outcome: serde_json::Value`; `execute_line` printed it and dropped it; `run_session_call` returned only `RunReport`; the `verify` arm in `main.rs` mapped `report.failed > 0` to `Failure::Check` and ignored findings. Engine `run_verify` (untouched) always emits `{"count", "findings": [{"severity": "error"|"warning"|"info", "code", "detail", "repair"}]}` (`crates/lightamer-engine/src/session.rs`, `finding.severity.name()`).

Change (all in `apps/lightamer-cli`, engine untouched):

1. `execute_line` returns `Option<serde_json::Value>`: `Some(outcome)` on ok, `None` on FAIL. Printed lines byte-identical (format strings untouched).
2. `run_single_call` discards it (`let _ =`).
3. `run_session_call` returns `Result<(RunReport, Option<serde_json::Value>), Error>`; the second item is the middle line's outcome (the `id` the caller named). `close`/`backup`/`template.save` call sites destructure and discard; only `verify` inspects.
4. New `pub fn count_error_findings(outcome: &serde_json::Value) -> usize` in `commands.rs`: counts array items of `outcome["findings"]` whose `severity` is the string `"error"`; missing/non-array `findings` counts 0 (the engine always emits the array, and an unexpected shape must not invent a failure).
5. `main.rs` `verify` arm: after `finish_session_report` passes (line failures keep the old `Check`), `if count > 0` return `Err(Failure::Check(format!("session verify reported {n} error-severity finding(s)")))` (singular/plural branched). `main`'s `Check` arm already prints one stderr line (`lightamer-cli: check failed: {msg}`) and exits 1: no new exit code, no extra print, stdout lines unchanged.

Why this shape: parsing the printed outcome line is forbidden, so the `Value` travels in-band from `execute_line` to the caller. A tuple (not a `RunReport` field) keeps the generic report free of verify-specific state; only the `verify` arm reads it, so `close`/`backup`/`save` and `run --file` (which never consults the counter; its exit stays failed-lines-only) are behavior-identical.

Tests (`tests/session_verify_exit.rs`, new file; technique mirrors `crates/lightamer-catalog/tests/verify.rs::verify_reports_torn_table_page_as_integrity_finding`: `sqlite_master` lookup of the `photos` rootpage, first two bytes flipped, never a hardcoded page): torn-table library via CLI `verify` exits 1 with the stderr line; healthy library exits 0; same three lines via `run --file` exit 0 with the same three outcome rows; warning-only (`missing_file`) exits 0; `count_error_findings` shape unit pins missing/non-array/empty/mixed/case. Reverse check: delete the severity condition, new tests go red; restore.

Docs: `apps/lightamer-cli/README.md` + `docs/SESSION.md` CLI + Verify sections record the exit-code rule.

### Q5: `execute_line` / `run_file` loop dedup (behavior-identical)

Fact: `run_file`'s loop and `execute_line` printed the same outcome row (two `format!` sites); `execute_line` hardcoded `line_states(engine, true, watched)`.

Change: `execute_line` takes `wants_session: bool` and passes it to `line_states`; `run_file`'s loop body becomes one `execute_line(&mut engine, &seen, &mut taken, lineno, line, &watched, wants_session, &mut emitter)` call; `run_single_call` and the three `run_session_call` sites pass `true` (exactly today's hardcoded value, so byte-identical by construction). One row format site remains. `#[expect(clippy::too_many_arguments)]` with reason on `execute_line` (8 params; B11-2/render.rs precedent: one line run with its context, a struct would just rename the args).

Proof: before the change, run a `b12x-` temp session + command file via `run --file`, save stdout + exit code under `/tmp`; after the change rerun and `cmp` byte-equal modulo the random session uuid (normalized with sed) with equal exit codes; `run_session` 6 tests, `session_cmds` 4 tests, `Scripts/rust-session-demo.sh` all green. Outputs pasted below (§Validation).

### Design review → disposition

Log: `waves/B12X-design-review.log`, head `GO / 2 issue` (body issues numbered 1., 2.; UTF-8 verified with the perl command, exit 0).

- [1, minor] count missing/non-array → 0 is fail-open; a future engine shape regression would silently exit 0. Accepted the tradeoff (don't invent failures); disposition: added a unit test pinning `missing/non-array findings → 0` as a change sentinel (`count_error_findings_counts_only_errors`).
- [2, minor] healthy + torn cannot distinguish "count errors" from "count all"; disposition: added warning/info-only (`missing_file`) → exit 0 case (`cli_session_verify_warning_only_stays_zero`), so the discriminator is "only error triggers".

Conclusion: GO, implemented as designed, no re-review needed.

## Changes (4 code commits)

- `a3243b54` feat(lightamer-cli): session verify exits 1 on error-severity findings (Q1: commands.rs execute_line/run_session_call/count_error_findings, main.rs 4 arms, new tests/session_verify_exit.rs, README, SESSION.md).
- `0acd10c3` test(lightamer-cli): run ca_demo fixed-crop evidence on demand (Q2: `#[ignore]` + reason; README demo line).
- `ad50f3b2` docs(catalog): correct two stale verify comments post-B12V (Q3: module docs 2 lines + test comment block).
- `a4bb97a8` docs(lightamer-cli): correct thumbnail_rgb8 expect reasons (Q4: both demos).
- `5db7a030` refactor(lightamer-cli): run run_file lines through execute_line (Q5: commands.rs only).
- (this commit) B12X report + design-review log + self-review log.

Q2 hand run: `CI=1 cargo test -p lightamer-cli --test ca_demo -- --nocapture` → 1 passed in 182.56 s (wall 3m9s); `/tmp/lightamer-ca-demo-test-*` dirs: none left (test cleans itself; verified with ls).
Q4 actual trigger (attribute lifted, scoped clippy): `casting f64 to f32 may truncate` at `rgb.push(quant8((channel / count) as f32))` (ashift_demo.rs:178, curve_demo.rs:175). Frame channels are f32 0..=1 (`Frame::as_slice() -> &[f32]`), so the honest reason is the f64 box mean narrowed back to f32 (~1e-7 relative, far below quant8's 1/255 step). Both reasons rewritten; if the lint ever stops firing the `expect` fails the build (no silent rot).
Q5 before/after: `/tmp/b12x-runfile-before.txt` vs after (session.new/verify/close via `run --file`): `cmp` byte-identical after normalizing the random session uuid (`sed -E 's/"uuid":"[^"]*"/"uuid":"UUID"/'`), exit 0 both times. Digest `13696086043340055060` identical across runs.

## Validation (full gate list, real commands + results)

- `Scripts/machine-guard.sh` → GUARD PASS (heavy=0 free=72%).
- `CI=1 cargo build --workspace --all-targets --locked` → exit 0; 0 `warning` lines; no `linker`/`duplicate symbol` lines.
- `CI=1 Scripts/rust-test.sh` → exit 0; `tests total passed=1432 failed=0 ignored=49` (expected: 1428 + 4 new passed, 48 + 1 ignored). Log has no warning/linker lines, no FAILED test-result lines.
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` → exit 0.
- `cargo xtask layers` → OK (31 crates, no violations).
- `cargo xtask check-order-sync --upstream .../Lightamer-rust-spike/refs/dt-master` → OK (97 modules).
- `cargo xtask check-no-iop-names` → OK (97 names, 4 roots clean).
- `cargo xtask check-ashift-manual` → OK (13 manual fields).
- `cargo xtask check-oracle-symbols` → OK (3 archives, 455 symbols, no duplicates).
- `cargo deny check` → exit 0; `advisories ok, bans ok, licenses ok, sources ok`. Yanked warnings present (pin-project-lite, sha2) — per sheet 不做, `Cargo.lock` untouched.
- `CI=1 Scripts/rust-budget.sh` → overall PASS (target/ 16545MB ≤ 20GB gate).
- `CI=1 Scripts/rust-session-demo.sh` → exit 0, ALL GREEN, no leftover `/tmp/lightamer-session-demo-*` (demo steps 2 and 5 use `session verify` on healthy libraries, still exit 0).
- Q5 scoped: `run_session` 6/6, `session_cmds` 4/4, `session_verify_exit` 4/4, lib `commands` 89/89.
- `cargo fmt --all --check` clean before every commit (one fmt fix folded into Q1's commit).

Q1 reverse-check real output (condition flipped to `Some("warning")`, then restored):

```text
test result: FAILED. 1 passed; 3 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.76s
failures:
    cli_session_verify_error_finding_exits_nonzero
    cli_session_verify_warning_only_stays_zero
    count_error_findings_counts_only_errors
```

(`cli_run_file_with_error_finding_stays_zero` stayed green, proving `run --file` never consults the counter.) Restored via file copy-back; `git status` showed only the intended Q1 files.

## Skills & scans

- Read before editing: ohmyrust SKILL.md + `references/agent-pitfalls.md` + `references/idiomatic-and-lints.md`; rust-best-practices SKILL.md; ponytail SKILL.md. Followed: no new deps, no new abstraction (tuple over struct for the outcome; `expect`+reason per codebase precedent instead of a params struct), `//` comments only say why, public items carry `///`.
- ohmyrust audit via dispatcher (`node .../ohmyrust.mjs audit --cwd ...`), read-only, no init/clean/gate, no tool installs, `Cargo.lock` untouched:
  - `apps/lightamer-cli`: hits are all pre-existing seams, zero new on this lane's lines — `commands.rs:209 RAW_BOOL_PARAM` is the pre-existing `line_states(engine, wants_session, ...)` signature (B13′; this lane only threads the flag through, and the new `execute_line` bool mirrors that established seam); `main.rs` SILENT_ERROR_DROP hits are all the pre-existing `let _ = flush(...)` EPIPE-quiet pattern; no hits in `ca_demo.rs`, `ashift_demo.rs`, `curve_demo.rs`, or the new `session_verify_exit.rs`.
  - `crates/lightamer-catalog`: no hits on `verify.rs` module docs or the edited comment; only pre-existing `tests/common` warns.
- Deviation logged: two 2-line mechanical deletions were done with `perl -pi -e` instead of the edit tool (test-file `let _ =` unit-value fix ×2). Semantically identical to an edit-tool change; not repeated afterward.

## 挂账 (dropped nothing; Q-order舍 unused)

All five items shipped. No new tech debt. Pre-existing notes, untouched per red lines: deny duplicate/yanked warnings (need user sign-off to touch deps); audit's pre-existing RAW_BOOL_PARAM/SILENT_ERROR_DROP/ALLOW_WITHOUT_REASON hits.

## Risks

- `count_error_findings` fail-open on unexpected outcome shapes (missing/non-array → 0): accepted by design, pinned by unit test; an engine shape change that drops the array would silently exit 0. The unit test is the tripwire.
- Q5 `execute_line` at 8 params carries `#[expect(clippy::too_many_arguments)]`: if a future refactor drops a param, the unfulfilled `expect` fails the build loudly (intended).
- `session verify` exit-1 now fires on any error-severity finding, including future error codes beyond `integrity` (only `integrity`/`dangling_reference` exist today): intended per user ruling, and `run --file` semantics intentionally differ (documented in both README and SESSION.md).

## Self-review disposition

Log: `waves/B12X-review.log`, head `PASS / 0 error + 1 minor` (body checkpoints numbered [1]–[8]; UTF-8 verified with the perl command, exit 0; tree verified clean after its reverse-check restore). Header counts findings (0 error + 1 minor = checkpoint [8]); the 8 numbered entries are review checkpoints, reconciled 1:1 below.

- [1] Q1 exit-code semantics: PASS, no action.
- [2] Q1 reverse check (its own run): PASS, matched my 3-red/1-green; restore verified clean. No action.
- [3] Q2 ignore + README: PASS (command strings verified identical). No action.
- [4] Q3 comments: PASS. No action.
- [5] Q4 reasons: PASS. No action.
- [6] Q5 equivalence + too_many_arguments precedent: PASS. No action.
- [7] Test validity (torn-page technique, control coverage, case-sensitivity pin): PASS. No action.
- [8] Cross-file consistency: minor — this report's Changes/Validation were `(pending…)` placeholders at review time. Disposition: filled in this commit; nothing else outstanding.

My own additions beyond the log: deviation note (perl use), deny yanked-warning disposition, review-log numbering reconciliation note above.

## Acceptance

- [x] Q1–Q5 implemented per design, 5 commits + this report commit, `refs #32`
- [x] Q1 reverse check output pasted (3 failed / 1 passed, then restored)
- [x] Q2 on-demand run timed (182.56 s) and no `/tmp` leftovers
- [x] Q4 actual trigger identified (f64→f32 at both `as f32` sites)
- [x] Q5 before/after byte-compare (`cmp` identical modulo uuid, exit 0 = 0)
- [x] full gates green (build/suite/doc/5 xtasks/deny/budget/session-demo), report filled, tmp cleaned, no push

## 塔台收割记录（2026-12-08）

- 边界与日志：6 提交（`a3243b54..0345bd92`，13 文件 +478/-45）全在许可路径；设计评审 `GO / 2 issue`（2 条编号）与自审 `PASS / 0 error + 1 minor`（8 条检查点，报告已对账）均为合法 UTF-8（`perl -MEncode` 退出 0）。
- 反向对照（塔台复验并还原，`git status` 干净）：(a) 中和计数 `.min(0)` → 1 败 3 过；(b) 不区分严重度 → 2 败 2 过；(c) `run_file` 接入计数 → 1 败 3 过；(e) 撤除 `ashift_demo.rs` `#[expect]` → clippy 恰在 `:180:33` 报 `casting f64 to f32 may truncate`。Q5 `wants_session` 属构造上不可观测重构，无反向对照，靠回归兜底。
- 按需与实跑：`ca_demo -- --ignored --nocapture` 180.08 s 通过无残留；CLI 实跑撕表页与撕索引页 `session verify --path` 均退出 1 + 单行 stderr，`run --file` 均退出 0 且 stdout 逐字节一致，健康库退出 0。
- 塔台独立全套与静态门：`rust-test.sh` **1432 / 0 / 49**（544 s，147 测试二进制、30 文档测试组，0 警告行）；rustdoc 0 警告；`layers` 31 / `check-order-sync` 97 / `check-no-iop-names` 97/4 / `check-ashift-manual` 13 / `check-oracle-symbols` 455；`cargo deny check` 四项 ok；`rust-budget.sh` PASS（`target/` 16545 MB）；`rust-session-demo.sh` ALL GREEN 无残留。
- 记账瑕疵：报告第 53 行 Q2 手跑命令漏写 `--ignored`（塔台已带 `--ignored` 实跑确认）；lane 自报两处小删改用 `perl -pi`；`count_error_findings` fail-open 形态已作为已知取舍入账。收割通过。
