// SPDX-License-Identifier: GPL-3.0-or-later
//! `session verify` exit-code semantics end to end through the built binary:
//! an `error`-severity finding exits 1 with one stderr line, `warning`/`info`
//! findings stay 0, and the same three lines via `run --file` stay 0 with
//! identical rows (only the subcommand maps findings to the exit code).
//!
//! The torn-page fixture mirrors
//! `crates/lightamer-catalog/tests/verify.rs::verify_reports_torn_table_page_as_integrity_finding`
//! (`sqlite_master` lookup of the `photos` rootpage, first two bytes flipped,
//! never a hardcoded page). Nothing here touches the real Application
//! Support dir or a photo library.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A fresh empty directory for one test, removed when dropped.
struct ScratchDir {
    path: PathBuf,
}

impl ScratchDir {
    fn new(tag: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("b12x-verify-exit-{n}-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let ours = self
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("b12x-verify-exit-"));
        if ours {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

fn binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_lightamer-cli"))
}

fn run_cli(
    args: &[&str],
    app_support: &Path,
) -> Result<std::process::Output, Box<dyn std::error::Error>> {
    let mut command = Command::new(binary());
    command.args(args);
    command.env("LIGHTAMER_APP_SUPPORT_DIR", app_support);
    Ok(command.output()?)
}

fn stdout_of(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr_of(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Creates `Demo` under `parent` via the CLI, registers one photo through
/// the catalog, merges the WAL, and closes: the database file at
/// `Demo/Demo.lmsessiondb` is complete on disk. When `with_file` is false
/// the photo file is never written, so verification reports a `warning`
/// (`missing_file`) and nothing else.
fn make_session_with_photo(
    parent: &Path,
    app_support: &Path,
    with_file: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let output = run_cli(
        &[
            "session",
            "new",
            "--name",
            "Demo",
            "--parent",
            &parent.to_string_lossy(),
        ],
        app_support,
    )?;
    assert!(output.status.success(), "session new failed");
    let root = parent.join("Demo");
    let mut session = lightamer_catalog::open_session(&root, "test")?;
    let photo_path = root.join("Capture/a1.arw");
    if with_file {
        std::fs::write(&photo_path, b"raw")?;
    }
    let stored_root = session.root().to_path_buf();
    lightamer_catalog::register_photo(
        session.connection_mut(),
        &stored_root,
        &photo_path,
        "a1.arw",
        Some(3),
    )?;
    lightamer_catalog::checkpoint(session.connection())?;
    lightamer_catalog::close_session(session)?;
    Ok(())
}

/// Copies the session at `src_root` (named `Demo`) to a sibling `Torn`
/// directory with the `photos` table page torn: the page comes from
/// `sqlite_master`, the 100-byte header and page 1 stay intact.
fn torn_copy(src_root: &Path, scratch: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let session = lightamer_catalog::open_session(src_root, "test")?;
    let target_page: i64 = session.connection().query_row(
        "SELECT rootpage FROM sqlite_master WHERE name = 'photos'",
        [],
        |row| row.get(0),
    )?;
    assert!(target_page > 1, "photos rootpage unexpectedly low");
    let page_size: i64 = session
        .connection()
        .query_row("PRAGMA page_size", [], |row| row.get(0))?;
    let offset = usize::try_from((target_page - 1) * page_size)
        .map_err(|_| "torn page offset overflowed")?;
    let db_path = session.db_path().to_path_buf();
    let db_bytes = std::fs::read(&db_path)?;
    assert!(db_bytes.len() > offset + 1, "library too small to tear");
    let mut torn = db_bytes;
    torn[offset] ^= 0xFF;
    torn[offset + 1] ^= 0xFF;
    let torn_root = scratch.join("Torn");
    std::fs::create_dir_all(torn_root.join("Capture"))?;
    std::fs::write(torn_root.join("Torn.lmsessiondb"), &torn)?;
    std::fs::write(torn_root.join("Capture/a1.arw"), b"raw")?;
    drop(session);
    Ok(torn_root)
}

#[test]
fn cli_session_verify_error_finding_exits_nonzero() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("error")?;
    let app_support = scratch.path().join("app-support");
    make_session_with_photo(scratch.path(), &app_support, true)?;

    // Healthy control: zero findings still exits 0.
    let demo = demo_str(scratch.path());
    let output = run_cli(&["session", "verify", "--path", &demo], &app_support)?;
    assert!(output.status.success(), "healthy verify failed");
    assert!(stdout_of(&output).contains(r#""count":0"#));

    // Tear the table page and verify the torn copy through the CLI.
    let torn_root = torn_copy(&scratch.path().join("Demo"), scratch.path())?;
    let torn = torn_root.to_string_lossy().into_owned();
    let output = run_cli(&["session", "verify", "--path", &torn], &app_support)?;
    let stdout = stdout_of(&output);
    let stderr = stderr_of(&output);
    assert_eq!(
        output.status.code(),
        Some(1),
        "error finding must exit 1: {stdout}"
    );
    // The three printed rows are unchanged (open, verify, close).
    assert!(stdout.contains("line 1: session.open ok"), "{stdout}");
    assert!(stdout.contains("line 2: session.verify ok"), "{stdout}");
    assert!(stdout.contains("line 3: session.close ok"), "{stdout}");
    assert!(stdout.contains(r#""severity":"error""#), "{stdout}");
    assert!(stdout.contains(r#""code":"integrity""#), "{stdout}");
    assert!(
        stderr.contains("session verify reported 1 error-severity finding"),
        "{stderr}"
    );
    Ok(())
}

#[test]
fn cli_session_verify_warning_only_stays_zero() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("warning")?;
    let app_support = scratch.path().join("app-support");
    make_session_with_photo(scratch.path(), &app_support, false)?;
    let demo = demo_str(scratch.path());
    let output = run_cli(&["session", "verify", "--path", &demo], &app_support)?;
    let stdout = stdout_of(&output);
    assert!(
        output.status.success(),
        "warning-only verify failed: {stdout}"
    );
    assert!(stdout.contains(r#""severity":"warning""#), "{stdout}");
    assert!(!stdout.contains(r#""severity":"error""#), "{stdout}");
    assert!(!stderr_of(&output).contains("error-severity"), "{stdout}");
    Ok(())
}

#[test]
fn cli_run_file_with_error_finding_stays_zero() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("runfile")?;
    let app_support = scratch.path().join("app-support");
    make_session_with_photo(scratch.path(), &app_support, true)?;
    let torn_root = torn_copy(&scratch.path().join("Demo"), scratch.path())?;
    let torn = torn_root.to_string_lossy().into_owned();
    let file = scratch.path().join("verify.jsonl");
    let text = format!(
        "{{\"id\": \"session.open\", \"params\": {{\"path\": {torn:?}}}}}\n\
         {{\"id\": \"session.verify\", \"params\": {{}}}}\n\
         {{\"id\": \"session.close\", \"params\": {{}}}}\n"
    );
    std::fs::write(&file, text)?;
    let output = run_cli(&["run", "--file", &file.to_string_lossy()], &app_support)?;
    let stdout = stdout_of(&output);
    assert!(output.status.success(), "run --file must stay 0: {stdout}");
    assert!(stdout.contains("line 1: session.open ok"), "{stdout}");
    assert!(stdout.contains("line 2: session.verify ok"), "{stdout}");
    assert!(stdout.contains("line 3: session.close ok"), "{stdout}");
    assert!(stdout.contains(r#""severity":"error""#), "{stdout}");
    Ok(())
}

#[test]
fn count_error_findings_counts_only_errors() {
    use lightamer_cli::commands::count_error_findings;
    use serde_json::json;
    assert_eq!(count_error_findings(&json!({})), 0);
    assert_eq!(count_error_findings(&json!({"findings": "nope"})), 0);
    assert_eq!(count_error_findings(&json!({"findings": []})), 0);
    assert_eq!(
        count_error_findings(&json!({"findings": [
            {"severity": "info"},
            {"severity": "warning"},
            {"severity": "error"},
            {"severity": "error"},
            {"severity": "ERROR"},
            {},
        ]})),
        2
    );
}

fn demo_str(root: &Path) -> String {
    root.join("Demo").to_string_lossy().into_owned()
}
