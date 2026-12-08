// SPDX-License-Identifier: GPL-3.0-or-later
//! Whole-package backup and restore: contents, refusal, cancellation.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
mod common;

use lightamer_catalog::{
    CatalogError, backup_session, check_empty_dest, close_session, create_session, open_session,
    restore_package,
};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};

use common::ScratchDir;

fn write_tree(root: &std::path::Path, files: &[&str]) -> Result<(), Box<dyn std::error::Error>> {
    for relative in files {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, format!("contents of {relative}"))?;
    }
    Ok(())
}

fn db_row_counts(db: &std::path::Path) -> Result<Vec<(String, i64)>, Box<dyn std::error::Error>> {
    let conn = rusqlite::Connection::open(db)?;
    let tables = [
        "_meta",
        "photos",
        "snapshots",
        "history_steps",
        "keywords",
        "photo_keywords",
        "albums",
        "album_photos",
        "favorites",
    ];
    let mut out = Vec::new();
    for table in tables {
        let count: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })?;
        out.push((table.to_owned(), count));
    }
    Ok(out)
}

/// The nine tables every row hash covers, in fixed order.
const HASH_TABLES: [&str; 9] = [
    "_meta",
    "photos",
    "snapshots",
    "history_steps",
    "keywords",
    "photo_keywords",
    "albums",
    "album_photos",
    "favorites",
];

/// FNV-1a 64 over bytes: the same offset basis and prime
/// `PhotoSettings::hash64` uses (`lightamer-history/src/settings.rs`),
/// applied here to row bytes instead of settings JSON. Hand-written so the
/// test needs no new dependency and no cross-crate type coupling; never
/// `std::hash::DefaultHasher` (its seed is process-local, unstable across runs).
fn fnv1a_64(bytes: &[u8], mut hash: u64) -> u64 {
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// One table's content hash: every row in `rowid` order, every column in
/// schema order, each value with a type tag so `1`, `1.0`, `"1"` and
/// `NULL` never collide.
fn table_row_hash(
    conn: &rusqlite::Connection,
    table: &str,
) -> Result<u64, Box<dyn std::error::Error>> {
    let mut stmt = conn.prepare(&format!("SELECT * FROM {table} ORDER BY rowid"))?;
    let width = stmt.column_count();
    let mut rows = stmt.query([])?;
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    while let Some(row) = rows.next()? {
        for index in 0..width {
            let value: rusqlite::types::Value = row.get(index)?;
            match value {
                rusqlite::types::Value::Null => {
                    hash = fnv1a_64(&[0x00], hash);
                }
                rusqlite::types::Value::Integer(n) => {
                    hash = fnv1a_64(&[0x01], hash);
                    hash = fnv1a_64(&n.to_be_bytes(), hash);
                }
                rusqlite::types::Value::Real(f) => {
                    hash = fnv1a_64(&[0x02], hash);
                    hash = fnv1a_64(&f.to_bits().to_be_bytes(), hash);
                }
                rusqlite::types::Value::Text(s) => {
                    hash = fnv1a_64(&[0x03], hash);
                    let len = u64::try_from(s.len()).map_err(|_| "text length overflowed")?;
                    hash = fnv1a_64(&len.to_be_bytes(), hash);
                    hash = fnv1a_64(s.as_bytes(), hash);
                }
                rusqlite::types::Value::Blob(b) => {
                    hash = fnv1a_64(&[0x04], hash);
                    let len = u64::try_from(b.len()).map_err(|_| "blob length overflowed")?;
                    hash = fnv1a_64(&len.to_be_bytes(), hash);
                    hash = fnv1a_64(&b, hash);
                }
            }
        }
    }
    Ok(hash)
}

/// Every table's row hash, in [`HASH_TABLES`] order.
fn db_row_hashes(db: &std::path::Path) -> Result<Vec<(String, u64)>, Box<dyn std::error::Error>> {
    let conn = rusqlite::Connection::open(db)?;
    let mut out = Vec::new();
    for table in HASH_TABLES {
        out.push((table.to_owned(), table_row_hash(&conn, table)?));
    }
    Ok(out)
}

#[test]
fn backup_duplicates_package_and_opens_directly() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("backup-ok")?;
    let session = create_session(scratch.path(), "Studio", "test")?;
    let root = session.root().to_path_buf();
    write_tree(
        &root,
        &[
            "Capture/a1.arw",
            "Capture/nested/a2.arw",
            "Selects/pick.arw",
            "Output/print.jpg",
            "Trash/gone.arw",
            "Cache/Thumbs/junk.bin",
        ],
    )?;
    // One committed row still sitting in the WAL must land in the backup.
    session.connection().execute(
        "INSERT INTO photos (uuid, path, path_kind, file_name, imported_at, current_hash) VALUES (?1, ?2, 0, ?3, 1, ?4)",
        rusqlite::params!["uuid-1", "Capture/a1.arw", "a1.arw", "h1"],
    )?;
    let dest = scratch.path().join("Studio-backup");
    let progress: RefCell<Vec<u64>> = RefCell::new(Vec::new());
    let stats = backup_session(
        &root,
        &dest,
        true,
        &|done| progress.borrow_mut().push(done),
        &|| false,
    )?;
    assert_eq!(stats.files, 5, "four dirs, Cache excluded: {stats:?}");
    assert!(stats.bytes > 0);
    assert_eq!(
        *progress.borrow(),
        vec![1, 2, 3, 4, 5],
        "one report per file, cumulative"
    );
    for relative in [
        "Studio-backup.lmsessiondb",
        "Capture/a1.arw",
        "Capture/nested/a2.arw",
        "Selects/pick.arw",
        "Output/print.jpg",
        "Trash/gone.arw",
        "Capture",
        "Selects",
        "Output",
        "Trash",
    ] {
        assert!(dest.join(relative).exists(), "missing {relative}");
    }
    assert!(!dest.join("Cache").exists(), "Cache must not travel");
    assert!(!dest.join("session.lock").exists(), "no lock file travels");
    let check: String = rusqlite::Connection::open(dest.join("Studio-backup.lmsessiondb"))?
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    assert_eq!(check, "ok");
    assert_eq!(
        db_row_counts(session.db_path())?,
        db_row_counts(&dest.join("Studio-backup.lmsessiondb"))?,
        "every table travels whole"
    );
    // The product opens directly as a session (under its own name).
    let reopened = open_session(&dest, "test")?;
    assert_eq!(
        db_row_counts(&dest.join("Studio-backup.lmsessiondb"))?.len(),
        9
    );
    close_session(reopened)?;
    drop(session);
    Ok(())
}

#[test]
fn backup_skips_trash_when_asked() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("backup-notrash")?;
    let session = create_session(scratch.path(), "Studio", "test")?;
    let root = session.root().to_path_buf();
    write_tree(&root, &["Capture/a1.arw", "Trash/gone.arw"])?;
    let dest = scratch.path().join("slim");
    let stats = backup_session(&root, &dest, false, &|_| {}, &|| false)?;
    assert_eq!(stats.files, 1);
    assert!(dest.join("Trash").is_dir(), "the shape keeps four dirs");
    assert!(
        std::fs::read_dir(dest.join("Trash"))?.next().is_none(),
        "Trash travels empty"
    );
    assert!(dest.join("Capture/a1.arw").is_file());
    drop(session);
    Ok(())
}

#[test]
fn backup_refuses_nonempty_dest_and_touches_nothing() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("backup-refuse")?;
    let session = create_session(scratch.path(), "Studio", "test")?;
    let root = session.root().to_path_buf();
    write_tree(&root, &["Capture/a1.arw"])?;
    let busy = scratch.path().join("busy");
    write_tree(&busy, &["someone.txt"])?;
    let before = common::relative_file_list(&busy)?;
    let err = backup_session(&root, &busy, true, &|_| {}, &|| false).expect_err("busy dest");
    assert!(matches!(err, CatalogError::NotEmpty(_)), "{err}");
    assert_eq!(
        common::relative_file_list(&busy)?,
        before,
        "refused means untouched"
    );
    assert!(matches!(
        check_empty_dest(&busy).expect_err("busy"),
        CatalogError::NotEmpty(_)
    ));
    // A destination that is a file, and a destination inside the source.
    let file_dest = scratch.path().join("afile");
    std::fs::write(&file_dest, "x")?;
    assert!(matches!(
        check_empty_dest(&file_dest).expect_err("file"),
        CatalogError::NotEmpty(_)
    ));
    let inside = root.join("Capture").join("nested-backup");
    let err = backup_session(&root, &inside, true, &|_| {}, &|| false).expect_err("inside");
    assert!(matches!(err, CatalogError::BadPath(_)), "{err}");
    assert!(!inside.exists());
    drop(session);
    Ok(())
}

#[test]
fn backup_cancelled_mid_run_removes_dest() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("backup-cancel")?;
    let session = create_session(scratch.path(), "Studio", "test")?;
    let root = session.root().to_path_buf();
    let mut files = Vec::new();
    for index in 0..300 {
        files.push(format!("Capture/f{index:04}.arw"));
    }
    let refs: Vec<&str> = files.iter().map(String::as_str).collect();
    write_tree(&root, &refs)?;
    // Cancel deterministically after five files (no timing involved).
    let stop = AtomicBool::new(false);
    let dest = scratch.path().join("half");
    let err = backup_session(
        &root,
        &dest,
        true,
        &|done| {
            if done >= 5 {
                stop.store(true, Ordering::SeqCst);
            }
        },
        &|| stop.load(Ordering::SeqCst),
    )
    .expect_err("cancelled");
    assert!(matches!(err, CatalogError::Cancelled), "{err}");
    assert!(!dest.exists(), "a created root is removed on cancel");
    // A pre-existing empty root survives as an empty root.
    let given = scratch.path().join("given");
    std::fs::create_dir(&given)?;
    stop.store(false, Ordering::SeqCst);
    let err = backup_session(
        &root,
        &given,
        true,
        &|done| {
            if done >= 5 {
                stop.store(true, Ordering::SeqCst);
            }
        },
        &|| stop.load(Ordering::SeqCst),
    )
    .expect_err("cancelled again");
    assert!(matches!(err, CatalogError::Cancelled), "{err}");
    assert!(given.is_dir());
    assert!(
        std::fs::read_dir(&given)?.next().is_none(),
        "only our own children are removed"
    );
    drop(session);
    Ok(())
}

#[test]
fn restore_brings_package_back_and_opens() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("restore-ok")?;
    let session = create_session(scratch.path(), "Studio", "test")?;
    let root = session.root().to_path_buf();
    write_tree(&root, &["Capture/a1.arw", "Trash/gone.arw"])?;
    session.connection().execute(
        "INSERT INTO photos (uuid, path, path_kind, file_name, imported_at, current_hash) VALUES (?1, ?2, 0, ?3, 1, ?4)",
        rusqlite::params!["uuid-1", "Capture/a1.arw", "a1.arw", "h1"],
    )?;
    let backup = scratch.path().join("vault");
    backup_session(&root, &backup, true, &|_| {}, &|| false)?;
    drop(session);
    let back = scratch.path().join("Studio-again");
    let progress = Cell::new(0);
    let stats = restore_package(&backup, &back, &|done| progress.set(done), &|| false)?;
    assert_eq!(stats.files, 2);
    assert_eq!(progress.get(), 2);
    assert!(back.join("Studio-again.lmsessiondb").is_file());
    assert!(back.join("Capture/a1.arw").is_file());
    assert!(back.join("Trash/gone.arw").is_file());
    let reopened = open_session(&back, "test")?;
    let photos: i64 =
        reopened
            .connection()
            .query_row("SELECT COUNT(*) FROM photos", [], |row| row.get(0))?;
    assert_eq!(photos, 1);
    close_session(reopened)?;
    Ok(())
}

#[test]
fn restore_refuses_a_source_without_a_database() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("restore-refuse")?;
    let empty = scratch.path().join("empty");
    std::fs::create_dir(&empty)?;
    let dest = scratch.path().join("nowhere");
    let err = restore_package(&empty, &dest, &|_| {}, &|| false).expect_err("no database");
    assert!(
        matches!(err, CatalogError::Missing(_) | CatalogError::BadPath(_)),
        "{err}"
    );
    assert!(!dest.exists(), "a refused restore touches nothing");
    Ok(())
}

/// Plants one row in every hashed table without checkpointing, so every
/// row below still sits in the WAL when the backup runs.
fn plant_full_house(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO snapshots (hash, json) VALUES ('h1', '{\"process\": 1}')",
        [],
    )?;
    conn.execute(
        "INSERT INTO photos (uuid, path, path_kind, file_name, imported_at, current_hash, process, cursor) VALUES ('uuid-1', 'Capture/a1.arw', 0, 'a1.arw', 1, 'h1', 1, 0)",
        [],
    )?;
    conn.execute(
        "INSERT INTO history_steps (photo_id, idx, label, snapshot_hash, created_at) VALUES (1, 0, 'import', 'h1', 1)",
        [],
    )?;
    conn.execute("INSERT INTO keywords (name) VALUES ('desert')", [])?;
    conn.execute(
        "INSERT INTO photo_keywords (photo_id, keyword_id) VALUES (1, 1)",
        [],
    )?;
    conn.execute(
        "INSERT INTO albums (name, kind, created_at) VALUES ('Picks', 'album', 1)",
        [],
    )?;
    conn.execute(
        "INSERT INTO album_photos (album_id, photo_id, position) VALUES (1, 1, 0)",
        [],
    )?;
    conn.execute(
        "INSERT INTO favorites (path, path_kind, name) VALUES ('/tmp/b12r-fav', 1, 'Fav')",
        [],
    )?;
    Ok(())
}

/// Backup then restore keeps every table's row hash: the WAL tail the
/// existing test leaves unmerged travels too. The old row-count comparison
/// stays untouched below the hash one.
#[test]
fn backup_restore_keeps_every_row_hash() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("backup-hashes")?;
    let session = create_session(scratch.path(), "Studio", "test")?;
    let root = session.root().to_path_buf();
    plant_full_house(session.connection())?;
    let backup = scratch.path().join("Vault");
    backup_session(&root, &backup, true, &|_| {}, &|| false)?;
    let restored = scratch.path().join("Back");
    restore_package(&backup, &restored, &|_| {}, &|| false)?;
    let restored_db = restored.join("Back.lmsessiondb");
    assert_eq!(
        db_row_counts(session.db_path())?,
        db_row_counts(&restored_db)?,
        "row counts still travel whole"
    );
    assert_eq!(
        db_row_hashes(session.db_path())?,
        db_row_hashes(&restored_db)?,
        "every table hash travels whole, WAL tail included"
    );
    drop(session);
    Ok(())
}

/// Reverse control: one more row in the source moves only its table's hash.
#[test]
fn row_hash_moves_when_the_source_moves() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = ScratchDir::new("backup-hash-moves")?;
    let session = create_session(scratch.path(), "Studio", "test")?;
    let root = session.root().to_path_buf();
    plant_full_house(session.connection())?;
    let backup = scratch.path().join("Vault");
    backup_session(&root, &backup, true, &|_| {}, &|| false)?;
    let restored = scratch.path().join("Back");
    restore_package(&backup, &restored, &|_| {}, &|| false)?;
    let restored_db = restored.join("Back.lmsessiondb");
    let before = db_row_hashes(session.db_path())?;
    assert_eq!(before, db_row_hashes(&restored_db)?, "starts equal");
    session.connection().execute(
        "INSERT INTO photos (uuid, path, path_kind, file_name, imported_at, current_hash, process, cursor) VALUES ('uuid-2', 'Capture/a2.arw', 0, 'a2.arw', 1, 'h1', 1, 0)",
        [],
    )?;
    let after = db_row_hashes(session.db_path())?;
    let after_restored = db_row_hashes(&restored_db)?;
    assert_eq!(after.len(), HASH_TABLES.len());
    for (((table, old), (_, new)), (_, kept)) in
        before.iter().zip(after.iter()).zip(after_restored.iter())
    {
        if table == "photos" {
            assert_ne!(new, old, "the touched table moves");
        } else {
            assert_eq!(new, old, "{table} stays");
            assert_eq!(kept, old, "{table} restored stays");
        }
    }
    drop(session);
    Ok(())
}
