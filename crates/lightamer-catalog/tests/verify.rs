// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only verification: healthy silence, broken rows reported, bytes kept.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
mod common;

use lightamer_catalog::{
    Finding, Severity, VERIFY_INLINE_PATH_LIMIT, checkpoint, create_session, display_aux_write,
    open_session, verify_session,
};

use common::ScratchDir;

fn insert_snapshot(conn: &rusqlite::Connection, hash: &str, json: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "INSERT INTO snapshots (hash, json) VALUES (?1, ?2)",
        rusqlite::params![hash, json],
    )
}

fn insert_photo(
    conn: &rusqlite::Connection,
    uuid: &str,
    path: &str,
    kind: i64,
    hash: &str,
    process: i64,
    cursor: i64,
) -> rusqlite::Result<usize> {
    conn.execute(
        "INSERT INTO photos (uuid, path, path_kind, file_name, imported_at, current_hash, process, cursor) VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6, ?7)",
        rusqlite::params![uuid, path, kind, "frame.arw", hash, process, cursor],
    )
}

fn finding_codes(findings: &[Finding]) -> Vec<&str> {
    let mut codes: Vec<&str> = findings.iter().map(|finding| finding.code).collect();
    codes.sort_unstable();
    codes.dedup();
    codes
}

#[test]
fn verify_healthy_session_reports_nothing() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("verify-quiet")?;
    let session = create_session(scratch.path(), "Studio", "test")?;
    insert_snapshot(session.connection(), "h1", "{\"process\": 1}")?;
    insert_photo(
        session.connection(),
        "uuid-1",
        "Capture/a1.arw",
        0,
        "h1",
        1,
        0,
    )?;
    session.connection().execute(
        "INSERT INTO history_steps (photo_id, idx, label, snapshot_hash, created_at) VALUES (1, 0, 'import', 'h1', 1)",
        [],
    )?;
    std::fs::write(session.root().join("Capture/a1.arw"), "raw")?;
    let report = verify_session(session.connection(), session.root(), false)?;
    assert!(report.findings.is_empty(), "{:?}", report.findings);
    drop(session);
    Ok(())
}

#[test]
fn verify_reports_each_planted_problem() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("verify-noisy")?;
    let session = create_session(scratch.path(), "Studio", "test")?;
    let conn = session.connection();
    insert_snapshot(conn, "h-orphan", "{\"process\": 1}")?;
    insert_snapshot(conn, "h-current", "{\"process\": 2}")?;
    insert_snapshot(conn, "h-step", "{\"process\": 1}")?;
    // Mirror says 1 but the snapshot says 2; the cursor overshoots the steps;
    // the file is absent from disk.
    insert_photo(conn, "uuid-1", "Capture/gone.arw", 0, "h-current", 1, 5)?;
    conn.execute(
        "INSERT INTO history_steps (photo_id, idx, label, snapshot_hash, created_at) VALUES (1, 0, 'import', 'h-step', 1)",
        [],
    )?;
    conn.execute(
        "INSERT INTO albums (name, kind, created_at) VALUES ('Picks', 'album', 1)",
        [],
    )?;
    conn.execute("INSERT INTO keywords (name) VALUES ('desert')", [])?;
    display_aux_write(conn, "{not json")?;
    // Dangling rows need foreign keys off (the session runs with them on).
    {
        let raw = rusqlite::Connection::open(session.db_path())?;
        raw.execute("PRAGMA foreign_keys = OFF", [])?;
        raw.execute(
            "INSERT INTO history_steps (photo_id, idx, label, snapshot_hash, created_at) VALUES (1, 1, 'import', 'h-gone', 1)",
            [],
        )?;
        raw.execute(
            "INSERT INTO history_steps (photo_id, idx, label, snapshot_hash, created_at) VALUES (999, 0, 'import', 'h-step', 1)",
            [],
        )?;
        raw.execute(
            "INSERT INTO album_photos (album_id, photo_id, position) VALUES (1, 999, 0)",
            [],
        )?;
        raw.execute(
            "INSERT INTO photo_keywords (photo_id, keyword_id) VALUES (999, 1)",
            [],
        )?;
    }
    let report = verify_session(session.connection(), session.root(), false)?;
    let codes = finding_codes(&report.findings);
    for want in [
        "orphan_snapshot",
        "dangling_reference",
        "cursor_out_of_range",
        "process_mirror_mismatch",
        "display_aux_unparseable",
        "missing_file",
    ] {
        assert!(codes.contains(&want), "{want} missing from {codes:?}");
    }
    assert!(
        report
            .findings
            .iter()
            .filter(|finding| finding.code == "dangling_reference")
            .count()
            >= 4,
        "all four dangling plants: {:?}",
        report.findings
    );
    // Every warning or error names its repair; none of them is silent.
    for finding in &report.findings {
        if finding.severity != Severity::Info {
            assert!(!finding.repair.is_empty(), "{finding:?} names no repair");
        }
        assert!(!finding.detail.is_empty(), "{finding:?} says nothing");
    }
    let orphan = report
        .findings
        .iter()
        .find(|finding| finding.code == "orphan_snapshot")
        .expect("orphan");
    assert_eq!(orphan.severity, Severity::Info);
    drop(session);
    Ok(())
}

#[test]
fn verify_writes_nothing() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("verify-readonly")?;
    let session = create_session(scratch.path(), "Studio", "test")?;
    insert_snapshot(session.connection(), "h1", "{\"process\": 1}")?;
    insert_photo(
        session.connection(),
        "uuid-1",
        "Capture/a1.arw",
        0,
        "h1",
        1,
        0,
    )?;
    std::fs::write(session.root().join("Capture/a1.arw"), "raw")?;
    // Merge the WAL first so the comparison is file against file.
    lightamer_catalog::checkpoint(session.connection())?;
    let before = std::fs::read(session.db_path())?;
    let report = verify_session(session.connection(), session.root(), false)?;
    assert!(report.findings.is_empty(), "{:?}", report.findings);
    let after = std::fs::read(session.db_path())?;
    assert_eq!(before, after, "verify moved database bytes");
    drop(session);
    Ok(())
}

#[test]
fn verify_defers_path_check_above_limit() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("verify-defer")?;
    let session = create_session(scratch.path(), "Studio", "test")?;
    insert_snapshot(session.connection(), "h1", "{\"process\": 1}")?;
    for index in 0..=VERIFY_INLINE_PATH_LIMIT {
        insert_photo(
            session.connection(),
            &format!("uuid-{index}"),
            &format!("Capture/f{index}.arw"),
            0,
            "h1",
            1,
            0,
        )?;
    }
    let report = verify_session(session.connection(), session.root(), false)?;
    let codes = finding_codes(&report.findings);
    assert!(codes.contains(&"path_scan_deferred"), "{codes:?}");
    assert!(
        !codes.contains(&"missing_file"),
        "deferred means no per-file findings: {codes:?}"
    );
    drop(session);
    Ok(())
}

/// A torn page inside the database file (header intact, one table page
/// damaged) opens but reports an `integrity` finding. Reverse control: the
/// same library pristine verifies clean.
#[test]
fn verify_reports_torn_page_as_integrity_finding() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("verify-torn-page")?;
    let session = create_session(scratch.path(), "Studio", "test")?;
    insert_snapshot(session.connection(), "h1", "{\"process\": 1}")?;
    insert_photo(
        session.connection(),
        "uuid-1",
        "Capture/a1.arw",
        0,
        "h1",
        1,
        0,
    )?;
    session.connection().execute(
        "INSERT INTO history_steps (photo_id, idx, label, snapshot_hash, created_at) VALUES (1, 0, 'import', 'h1', 1)",
        [],
    )?;
    std::fs::write(session.root().join("Capture/a1.arw"), "raw")?;
    // Reverse control: pristine verifies clean.
    let clean = verify_session(session.connection(), session.root(), false)?;
    assert!(clean.findings.is_empty(), "{:?}", clean.findings);
    // Merge the WAL so the byte flip lands on the database file itself.
    checkpoint(session.connection())?;
    // Tear an index page the content checks never traverse: the favorites
    // autoindex root (looked up, never hard-coded). Tables stay readable, so
    // verification returns a report with the damage as a finding instead of
    // failing outright; the 100-byte header and page 1 stay intact. (A torn
    // table page also opens, but the later content checks then fail outright
    // instead of reporting: probed 2026-12-08, `photos` table page tears
    // `open_session` yet fails `verify_session` past `check_integrity`.)
    let target_page: i64 = session.connection().query_row(
        "SELECT rootpage FROM sqlite_master WHERE name = 'sqlite_autoindex_favorites_1'",
        [],
        |row| row.get(0),
    )?;
    let page_size: i64 = session
        .connection()
        .query_row("PRAGMA page_size", [], |row| row.get(0))?;
    let offset = usize::try_from((target_page - 1) * page_size)
        .map_err(|_| "torn page offset overflowed")?;
    let db_bytes = std::fs::read(session.db_path())?;
    assert!(db_bytes.len() > offset + 1, "library too small to tear");
    let mut torn = db_bytes;
    torn[offset] ^= 0xFF;
    torn[offset + 1] ^= 0xFF;
    // Same session name under a second root (the database file must match
    // its directory); the photo file travels so only integrity findings fire.
    let torn_root = scratch.path().join("Torn");
    std::fs::create_dir_all(torn_root.join("Capture"))?;
    std::fs::write(torn_root.join("Torn.lmsessiondb"), &torn)?;
    std::fs::write(torn_root.join("Capture/a1.arw"), "raw")?;
    // Precheck: the raw check is not ok on this copy (loud failure, not a
    // silent pass). A torn page either yields non-ok rows or aborts the
    // query itself; both count as torn.
    let raw = rusqlite::Connection::open(torn_root.join("Torn.lmsessiondb"))?;
    let mut stmt = raw.prepare("PRAGMA integrity_check")?;
    let mut scanned = stmt.query([])?;
    let mut healthy = true;
    loop {
        match scanned.next() {
            Ok(Some(row)) => {
                let line: String = row.get(0)?;
                healthy = healthy && line == "ok";
            }
            Ok(None) => break,
            Err(_) => {
                healthy = false;
                break;
            }
        }
    }
    assert!(!healthy, "torn fixture still verifies clean");
    // The torn library still opens (its `_meta` pages are intact).
    let torn_session = open_session(&torn_root, "test")?;
    let report = verify_session(torn_session.connection(), torn_session.root(), false)?;
    let integrity: Vec<&Finding> = report
        .findings
        .iter()
        .filter(|finding| finding.code == "integrity")
        .collect();
    assert_eq!(integrity.len(), 1, "{:?}", report.findings);
    assert_eq!(report.findings.len(), 1, "{:?}", report.findings);
    assert_eq!(integrity[0].severity, Severity::Error);
    assert_eq!(integrity[0].repair, "session.restore");
    assert!(!integrity[0].detail.is_empty(), "{:?}", integrity[0]);
    drop(torn_session);
    drop(session);
    Ok(())
}

/// A torn `photos` table page makes the integrity check itself refuse (the
/// query errors instead of returning rows): verification still returns a
/// report with one `integrity` finding instead of failing outright.
/// Reverse control: the same library pristine verifies clean.
#[test]
fn verify_reports_torn_table_page_as_integrity_finding() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("verify-torn-table")?;
    let session = create_session(scratch.path(), "Studio", "test")?;
    insert_snapshot(session.connection(), "h1", "{\"process\": 1}")?;
    insert_photo(
        session.connection(),
        "uuid-1",
        "Capture/a1.arw",
        0,
        "h1",
        1,
        0,
    )?;
    session.connection().execute(
        "INSERT INTO history_steps (photo_id, idx, label, snapshot_hash, created_at) VALUES (1, 0, 'import', 'h1', 1)",
        [],
    )?;
    std::fs::write(session.root().join("Capture/a1.arw"), "raw")?;
    // Reverse control: pristine verifies clean.
    let clean = verify_session(session.connection(), session.root(), false)?;
    assert!(clean.findings.is_empty(), "{:?}", clean.findings);
    // Merge the WAL so the byte flip lands on the database file itself.
    checkpoint(session.connection())?;
    // Tear the `photos` table page (looked up, never hard-coded). Content
    // checks traverse this page, so without the integrity short-circuit
    // they fail the whole verification; the 100-byte header and page 1
    // stay intact.
    let target_page: i64 = session.connection().query_row(
        "SELECT rootpage FROM sqlite_master WHERE name = 'photos'",
        [],
        |row| row.get(0),
    )?;
    assert!(
        target_page > 1,
        "photos rootpage unexpectedly low: {target_page}"
    );
    let page_size: i64 = session
        .connection()
        .query_row("PRAGMA page_size", [], |row| row.get(0))?;
    let offset = usize::try_from((target_page - 1) * page_size)
        .map_err(|_| "torn page offset overflowed")?;
    let db_bytes = std::fs::read(session.db_path())?;
    assert!(db_bytes.len() > offset + 1, "library too small to tear");
    let mut torn = db_bytes;
    torn[offset] ^= 0xFF;
    torn[offset + 1] ^= 0xFF;
    // Same session name under a second root (the database file must match
    // its directory); the photo file travels so only integrity findings fire.
    let torn_root = scratch.path().join("Torn");
    std::fs::create_dir_all(torn_root.join("Capture"))?;
    std::fs::write(torn_root.join("Torn.lmsessiondb"), &torn)?;
    std::fs::write(torn_root.join("Capture/a1.arw"), "raw")?;
    // Precheck: mirror check_integrity (prepare plus row reads in one
    // closure) and require the query itself to refuse. A torn page that
    // merely yields non-ok rows travels the old arm and fails this fixture
    // loudly instead of passing silently.
    let raw = rusqlite::Connection::open(torn_root.join("Torn.lmsessiondb"))?;
    let probe: Result<Vec<String>, rusqlite::Error> = (|| {
        let mut stmt = raw.prepare("PRAGMA integrity_check")?;
        let rows = stmt
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(rows)
    })();
    let saw_err = probe.is_err();
    assert!(
        saw_err,
        "torn fixture did not refuse integrity_check: {probe:?}"
    );
    // The torn library still opens (its `_meta` pages are intact).
    let torn_session = open_session(&torn_root, "test")?;
    let report = verify_session(torn_session.connection(), torn_session.root(), false)?;
    assert_eq!(report.findings.len(), 1, "{:?}", report.findings);
    let integrity = &report.findings[0];
    assert_eq!(integrity.code, "integrity");
    assert_eq!(integrity.severity, Severity::Error);
    assert_eq!(integrity.repair, "session.restore");
    assert!(!integrity.detail.is_empty(), "{integrity:?}");
    drop(torn_session);
    drop(session);
    Ok(())
}
