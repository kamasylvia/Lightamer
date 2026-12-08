// SPDX-License-Identifier: GPL-3.0-or-later
//! `session` / `template` subcommands end to end through the built binary:
//! new, verify, backup, restore, open, close, template.save, the double-open
//! refusal, the missing-session refusal, and HELP coverage.
//!
//! Every invocation is one process with a fresh engine; the `--path`
//! locator opens the on-disk session, runs the command, then closes it.
//! Nothing here touches the real Application Support dir or a photo library.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A fresh empty directory for one test, removed when dropped.
struct ScratchDir {
    path: PathBuf,
}

impl ScratchDir {
    fn new(tag: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("b12r-cli-session-{}-{n}-{tag}", std::process::id()));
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
            .is_some_and(|name| name.starts_with("b12r-cli-session-"));
        if ours {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

fn binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_lightamer-cli"))
}

fn run_subcommand(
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

/// Starts `run --file hold.jsonl --hold 20` in the background and waits for
/// its `hold: keeping` line, so the session lock is provably held.
fn spawn_holder(
    file: &Path,
    app_support: &Path,
) -> Result<(Child, String), Box<dyn std::error::Error>> {
    let mut child = Command::new(binary())
        .arg("run")
        .arg("--file")
        .arg(file)
        .arg("--hold")
        .arg("20")
        .env("LIGHTAMER_APP_SUPPORT_DIR", app_support)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let reader = BufReader::new(child.stdout.take().expect("piped stdout"));
    let deadline = Instant::now() + Duration::from_secs(30);
    for line in reader.lines() {
        let line = line?;
        if line.contains("hold: keeping") {
            return Ok((child, line));
        }
        if Instant::now() > deadline {
            break;
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    Err("holder never reported hold: keeping".into())
}

#[test]
fn cli_session_subcommands_full_chain() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("chain")?;
    let root = scratch.path();
    let app_support = root.join("app-support");
    let parent = root.to_string_lossy().into_owned();
    let demo: String = root.join("Demo").to_string_lossy().into_owned();
    let backup: String = root.join("Vault").to_string_lossy().into_owned();
    let restored: String = root.join("Back").to_string_lossy().into_owned();

    // new
    let output = run_subcommand(
        &["session", "new", "--name", "Demo", "--parent", &parent],
        &app_support,
    )?;
    let stdout = stdout_of(&output);
    assert!(output.status.success(), "session new failed: {stdout}");
    assert!(stdout.contains("line 1: session.new ok"), "{stdout}");
    assert!(root.join("Demo/Demo.lmsessiondb").is_file(), "{stdout}");

    // verify: zero findings (open, verify, close in one go)
    let output = run_subcommand(&["session", "verify", "--path", &demo], &app_support)?;
    let stdout = stdout_of(&output);
    assert!(output.status.success(), "session verify failed: {stdout}");
    assert!(stdout.contains("line 1: session.open ok"), "{stdout}");
    assert!(stdout.contains("line 2: session.verify ok"), "{stdout}");
    assert!(stdout.contains(r#""count":0"#), "{stdout}");
    assert!(stdout.contains("line 3: session.close ok"), "{stdout}");

    // placeholder, then backup
    std::fs::write(root.join("Demo/Capture/placeholder.txt"), b"")?;
    let output = run_subcommand(
        &["session", "backup", "--path", &demo, "--dest", &backup],
        &app_support,
    )?;
    let stdout = stdout_of(&output);
    assert!(output.status.success(), "session backup failed: {stdout}");
    assert!(stdout.contains("line 2: session.backup ok"), "{stdout}");
    assert!(
        stdout.contains("finished success=true cancelled=false"),
        "{stdout}"
    );
    assert!(
        root.join("Vault/Capture/placeholder.txt").is_file(),
        "{stdout}"
    );

    // restore elsewhere, then open, verify, close the restored copy
    let output = run_subcommand(
        &[
            "session", "restore", "--backup", &backup, "--dest", &restored,
        ],
        &app_support,
    )?;
    let stdout = stdout_of(&output);
    assert!(output.status.success(), "session restore failed: {stdout}");
    assert!(stdout.contains("line 1: session.restore ok"), "{stdout}");
    assert!(
        root.join("Back/Capture/placeholder.txt").is_file(),
        "{stdout}"
    );
    for verb in ["open", "verify", "close"] {
        let output = run_subcommand(&["session", verb, "--path", &restored], &app_support)?;
        let stdout = stdout_of(&output);
        assert!(output.status.success(), "session {verb} failed: {stdout}");
        assert!(stdout.contains(&format!("session.{verb} ok")), "{stdout}");
    }
    let output = run_subcommand(&["session", "verify", "--path", &restored], &app_support)?;
    assert!(stdout_of(&output).contains(r#""count":0"#), "{stdout}");

    // template.save lands under the overridden directory
    let output = run_subcommand(
        &["template", "save", "--path", &demo, "--name", "Desk"],
        &app_support,
    )?;
    let stdout = stdout_of(&output);
    assert!(output.status.success(), "template save failed: {stdout}");
    assert!(stdout.contains("line 2: template.save ok"), "{stdout}");
    assert!(app_support.join("Desk.json").is_file(), "{stdout}");

    // close --path on an already-closed session is a checkpoint round trip
    let output = run_subcommand(&["session", "close", "--path", &demo], &app_support)?;
    let stdout = stdout_of(&output);
    assert!(output.status.success(), "session close failed: {stdout}");
    assert!(stdout.contains("line 2: session.close ok"), "{stdout}");
    Ok(())
}

#[test]
fn cli_session_open_refused_while_held() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("held")?;
    let root = scratch.path();
    let app_support = root.join("app-support");
    let parent = root.to_string_lossy().into_owned();
    let demo: String = root.join("Demo").to_string_lossy().into_owned();

    let output = run_subcommand(
        &["session", "new", "--name", "Demo", "--parent", &parent],
        &app_support,
    )?;
    assert!(output.status.success(), "setup new failed");

    // The holder parks the session; the foreground open must be refused.
    let hold_file = root.join("hold.jsonl");
    std::fs::write(
        &hold_file,
        format!(
            "{}\n",
            serde_json::json!({"id": "session.open", "params": {"path": demo}})
        ),
    )?;
    let (mut holder, keeping) = spawn_holder(&hold_file, &app_support)?;
    assert!(keeping.contains("hold: keeping"), "{keeping}");
    let output = run_subcommand(&["session", "open", "--path", &demo], &app_support)?;
    let stdout = stdout_of(&output);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let _ = holder.kill();
    let _ = holder.wait();
    assert!(!output.status.success(), "double open accepted: {stdout}");
    assert_eq!(
        output.status.code(),
        Some(1),
        "check failure, not usage: {stdout}"
    );
    assert!(stdout.contains("already open"), "{stdout}\n{stderr}");

    // After the holder dies the same open succeeds.
    let output = run_subcommand(&["session", "open", "--path", &demo], &app_support)?;
    let stdout = stdout_of(&output);
    assert!(
        output.status.success(),
        "reopen after kill failed: {stdout}"
    );
    assert!(stdout.contains("line 1: session.open ok"), "{stdout}");
    Ok(())
}

#[test]
fn cli_session_verify_refuses_missing_session() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("missing")?;
    let app_support = scratch.path().join("app-support");
    let nowhere: String = scratch
        .path()
        .join("nowhere")
        .to_string_lossy()
        .into_owned();
    let output = run_subcommand(&["session", "verify", "--path", &nowhere], &app_support)?;
    let stdout = stdout_of(&output);
    assert!(
        !output.status.success(),
        "verify of nothing passed: {stdout}"
    );
    assert_eq!(
        output.status.code(),
        Some(1),
        "check failure, not usage: {stdout}"
    );
    assert!(stdout.contains("FAIL"), "{stdout}");
    // Usage errors stay exit 2: a missing flag is not a check failure.
    let output = run_subcommand(&["session", "verify"], &app_support)?;
    assert_eq!(
        output.status.code(),
        Some(2),
        "missing --path must be usage"
    );
    Ok(())
}

#[test]
fn cli_help_lists_all_session_subcommands() -> Result<(), Box<dyn std::error::Error>> {
    let mut command = Command::new(binary());
    command.arg("help");
    let output = command.output()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    for needle in [
        "session new",
        "session open",
        "session close",
        "session verify",
        "session backup",
        "session restore",
        "template save",
    ] {
        assert!(stdout.contains(needle), "HELP misses {needle}:\n{stdout}");
    }
    Ok(())
}
