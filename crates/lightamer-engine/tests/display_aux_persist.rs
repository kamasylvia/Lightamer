// SPDX-License-Identifier: GPL-3.0-or-later
//! `display.set` on real sessions: persistence, reopen recovery, verify.
#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]

#[allow(dead_code)] // this target never uses the shared helpers
mod common;
#[allow(dead_code)] // this target leaves some helpers of this module unused
mod real_common;

use lightamer_engine::Engine;
use lightamer_history::SettingValue;
use lightamer_iop_traits::ModuleFlags;
use serde_json::json;

use real_common::{close_fixture, open_real_fixture};

/// The registry's display assist id, resolved by flags (never named here).
fn assist_id() -> String {
    lightamer_registry::all_descs()
        .into_iter()
        .find(|desc| {
            desc.flags.is_some_and(|flags| {
                flags.contains(ModuleFlags::NO_HISTORY_STACK)
                    && flags.contains(ModuleFlags::DISPLAY_ASSIST)
            })
        })
        .expect("a display assist")
        .id
        .to_owned()
}

#[test]
fn display_aux_persists_and_reopens() -> Result<(), Box<dyn std::error::Error>> {
    let assist = assist_id();
    let mut fixture = open_real_fixture("display-aux", 1)?;
    let photo = fixture.uuids[0].clone();
    fixture.engine.execute(
        "display.set",
        &json!({"module": assist, "enabled": false,
                "patch": {"upper": {"type": "float", "value": 80.0},
                          "lower": {"type": "float", "value": -6.0}}}),
    )?;
    // No photo history from a display edit.
    assert_eq!(fixture.engine.photo_len(&photo), Some(1));
    let out = fixture.engine.execute("session.verify", &json!({}))?;
    assert_eq!(out.get("findings"), Some(&json!([])), "{out}");
    let root = fixture.root.clone();
    close_fixture(&mut fixture)?;
    assert!(fixture.engine.display_aux().is_empty());

    let mut engine = Engine::new();
    engine.execute("session.open", &json!({"path": root.to_string_lossy()}))?;
    let entry = engine.display_aux_for(&assist).expect("restored entry");
    assert!(!entry.enabled);
    assert_eq!(entry.params.get("upper"), Some(&SettingValue::Float(80.0)));
    assert_eq!(entry.params.get("lower"), Some(&SettingValue::Float(-6.0)));
    assert_eq!(engine.photo_len(&photo), Some(1));
    let out = engine.execute("session.verify", &json!({}))?;
    assert_eq!(out.get("findings"), Some(&json!([])), "{out}");
    engine.execute("session.close", &json!({}))?;
    Ok(())
}

#[test]
fn corrupt_display_aux_reopens_empty_without_blocking() -> Result<(), Box<dyn std::error::Error>> {
    let assist = assist_id();
    let mut fixture = open_real_fixture("display-corrupt", 0)?;
    fixture.engine.execute(
        "display.set",
        &json!({"module": assist, "patch": {"upper": {"type": "float", "value": 70.0}}}),
    )?;
    assert_eq!(fixture.engine.display_aux().len(), 1);
    {
        let conn = rusqlite::Connection::open(&fixture.db)?;
        conn.execute(
            "UPDATE _meta SET value = '{oops' WHERE key = 'display_aux'",
            [],
        )?;
    }
    let root = fixture.root.clone();
    close_fixture(&mut fixture)?;

    let mut engine = Engine::new();
    engine.execute("session.open", &json!({"path": root.to_string_lossy()}))?;
    assert!(
        engine.display_aux().is_empty(),
        "corrupt row reads as empty"
    );
    let out = engine.execute("session.verify", &json!({}))?;
    let findings = out.get("findings").expect("findings list");
    assert!(
        findings.as_array().is_some_and(|list| list
            .iter()
            .any(|f| f.get("code") == Some(&json!("display_aux_unparseable")))),
        "{out}"
    );
    engine.execute("session.close", &json!({}))?;
    Ok(())
}
