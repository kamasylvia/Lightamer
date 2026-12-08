// SPDX-License-Identifier: GPL-3.0-or-later
//! The `display.*` commands: session-wide display assists.
//!
//! Display assists (the clipping indicators) are view state, not photo
//! edits: one entry per module id for the whole session, switched and
//! thresholded here, rendered only on the Full pipe. `display.set` never
//! writes a history step — every photo's steps and cursor stay untouched —
//! and reports through [`Event::DisplayChanged`][crate::Event::DisplayChanged],
//! never `PhotoChanged`. Drafts hold the entries in memory; real sessions
//! persist them to the store's `display_aux` row and restore them on open.

use std::collections::BTreeMap;

use lightamer_history::{ModuleInstance, SettingValue};
use lightamer_iop_traits::ModuleFlags;
use serde_json::{Map, Value, json};

use crate::command::{
    self, CommandSpec, Outcome, ParamKind, ParamSpec, RunCtx, flag_opt, patch_req, text_req,
};
use crate::develop::parse_patch;
use crate::engine::{DisplayAuxEntry, Engine};
use crate::error::CommandError;
use crate::event::Event;

/// The `display.*` specs, in command-id order.
pub(crate) static SPECS: &[CommandSpec] = &[CommandSpec {
    id: "display.set",
    summary: "Sets one display assist's switch and parameters, session-wide.",
    params: &[
        ParamSpec {
            name: "module",
            kind: ParamKind::Text,
            required: true,
            doc: "The module id; must be a display assist.",
        },
        ParamSpec {
            name: "patch",
            kind: ParamKind::Patch,
            required: true,
            doc: "Parameter names to tagged setting values (may be empty).",
        },
        ParamSpec {
            name: "enabled",
            kind: ParamKind::Flag,
            required: false,
            doc: "The assist switch (default keeps, or enables when new).",
        },
    ],
    needs_session: true,
    enabled: command::always,
    run: run_set,
}];

/// Decodes one `display_aux` row into entries: `None` when the row is
/// corrupt or misshapen (the caller falls back to empty; verify flags it).
pub(crate) fn decode_aux(json: &str) -> Option<BTreeMap<String, DisplayAuxEntry>> {
    if json.is_empty() {
        return None;
    }
    let map: BTreeMap<String, AuxWire> = serde_json::from_str(json).ok()?;
    let mut out = BTreeMap::new();
    for (module, wire) in map {
        out.insert(
            module,
            DisplayAuxEntry {
                enabled: wire.enabled,
                params: wire.params,
            },
        );
    }
    Some(out)
}

/// Encodes entries into one canonical `display_aux` row (sorted by module,
/// then by parameter, like the history canonical bytes).
pub(crate) fn encode_aux(entries: &BTreeMap<String, DisplayAuxEntry>) -> Option<String> {
    let mut map = BTreeMap::new();
    for (module, entry) in entries {
        map.insert(
            module.clone(),
            AuxWire {
                enabled: entry.enabled,
                params: entry.params.clone(),
            },
        );
    }
    serde_json::to_string(&map).ok()
}

/// One entry on the wire: the switch plus the parameter map.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct AuxWire {
    enabled: bool,
    #[serde(default)]
    params: BTreeMap<String, SettingValue>,
}

fn run_set(
    engine: &mut Engine,
    params: &Map<String, Value>,
    ctx: &mut RunCtx,
) -> Result<Outcome, CommandError> {
    const CMD: &str = "display.set";
    if engine.has_real_session() {
        return crate::real::display_set(engine, params, ctx);
    }
    let (module, entry) = checked_entry(engine, CMD, params)?;
    engine.display_aux_mut().insert(module.clone(), entry);
    ctx.emit(Event::DisplayChanged { module });
    Ok(json!({"updated": 1}))
}

/// Validates the shared `display.set` arguments against the registry: the
/// module must exist and carry both `NO_HISTORY_STACK` and `DISPLAY_ASSIST`,
/// and the patch must validate against its declared fields. Returns the
/// module id plus the merged next entry (missing reads as enabled).
pub(crate) fn checked_entry(
    engine: &Engine,
    cmd: &str,
    params: &Map<String, Value>,
) -> Result<(String, DisplayAuxEntry), CommandError> {
    let module = text_req(cmd, params, "module")?;
    let enabled = flag_opt(cmd, params, "enabled")?;
    let raw_patch = patch_req(cmd, params)?;
    let patch = parse_patch(cmd, &raw_patch)?;
    let Some(flags) = engine.flags_for(&module) else {
        return Err(CommandError::BadParam {
            cmd: cmd.to_owned(),
            key: "module".to_owned(),
            reason: format!("unknown module '{module}'"),
        });
    };
    if !flags.contains(ModuleFlags::NO_HISTORY_STACK)
        || !flags.contains(ModuleFlags::DISPLAY_ASSIST)
    {
        return Err(CommandError::BadParam {
            cmd: cmd.to_owned(),
            key: "module".to_owned(),
            reason: format!("module '{module}' is not a display assist"),
        });
    }
    let Some(desc) = engine.params_for(&module) else {
        return Err(CommandError::BadParam {
            cmd: cmd.to_owned(),
            key: "module".to_owned(),
            reason: format!("unknown module '{module}'"),
        });
    };
    ModuleInstance {
        module: module.clone(),
        multi: 0,
        name: None,
        enabled: enabled.unwrap_or(true),
        params: patch.iter().cloned().collect(),
        blend: None,
    }
    .validate(desc)
    .map_err(|err| CommandError::BadParam {
        cmd: cmd.to_owned(),
        key: "patch".to_owned(),
        reason: err.to_string(),
    })?;
    let mut entry = engine.display_aux_for(&module).unwrap_or(DisplayAuxEntry {
        enabled: true,
        params: BTreeMap::new(),
    });
    for (name, value) in patch {
        entry.params.insert(name, value);
    }
    if let Some(flag) = enabled {
        entry.enabled = flag;
    }
    Ok((module, entry))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use std::cell::RefCell;
    use std::rc::Rc;

    use lightamer_history::SettingValue;
    use lightamer_iop_traits::{ModuleFlags, ParamField, ParamType, ParamsDesc};
    use serde_json::json;

    use crate::engine::Engine;
    use crate::error::CommandError;
    use crate::event::{Event, Listener};

    /// Module ids resolved from the registry by flags (never named here);
    /// the `check-no-iop-names` task enforces the namelessness.
    struct FlagModules {
        /// `NO_HISTORY_STACK` + `DISPLAY_ASSIST`: the display assist.
        assist: String,
        /// `NO_HISTORY_STACK` without `DISPLAY_ASSIST`: not settable anywhere.
        no_stack: String,
        /// Neither flag: an ordinary history module.
        plain: String,
    }

    fn flag_modules() -> FlagModules {
        let mut assist = None;
        let mut no_stack = None;
        let mut plain = None;
        for desc in lightamer_registry::all_descs() {
            let flags = desc.flags.unwrap_or_else(ModuleFlags::empty);
            if flags.contains(ModuleFlags::NO_HISTORY_STACK)
                && flags.contains(ModuleFlags::DISPLAY_ASSIST)
            {
                assist.get_or_insert_with(|| desc.id.to_owned());
            } else if flags.contains(ModuleFlags::NO_HISTORY_STACK) {
                no_stack.get_or_insert_with(|| desc.id.to_owned());
            } else if desc.flags.is_some() {
                plain.get_or_insert_with(|| desc.id.to_owned());
            }
        }
        FlagModules {
            assist: assist.expect("a display assist"),
            no_stack: no_stack.expect("a no-history module"),
            plain: plain.expect("an ordinary module"),
        }
    }

    fn open_draft() -> Engine {
        Engine::open_draft(["a", "b"])
    }

    fn watch(engine: &mut Engine) -> Rc<RefCell<Vec<Event>>> {
        let seen: Rc<RefCell<Vec<Event>>> = Rc::new(RefCell::new(Vec::new()));
        let seen_in = Rc::clone(&seen);
        let listener: Listener = Rc::new(move |event, _| seen_in.borrow_mut().push(event.clone()));
        engine.subscribe(listener);
        seen
    }

    #[test]
    fn assist_fields_validate_and_plain_modules_refuse() {
        let mods = flag_modules();
        let desc = lightamer_registry::find(&mods.assist).expect("desc");
        let fields = desc.params.fields.expect("fields");
        assert!(
            fields
                .iter()
                .any(|f: &ParamField| f.name == "lower" && f.ty == ParamType::Float)
        );
        assert!(
            fields
                .iter()
                .any(|f: &ParamField| f.name == "upper" && f.ty == ParamType::Float)
        );

        let mut engine = open_draft();
        // A display assist accepts a threshold patch.
        engine
            .execute(
                "display.set",
                &json!({"module": mods.assist, "patch": {"upper": {"type": "float", "value": 90.0}}}),
            )
            .expect("assist set runs");
        // A mistyped value is a patch error.
        let err = engine
            .execute(
                "display.set",
                &json!({"module": mods.assist, "patch": {"upper": {"type": "int", "value": 90}}}),
            )
            .expect_err("mistyped patch");
        assert!(
            matches!(err, CommandError::BadParam { ref key, .. } if key == "patch"),
            "{err}"
        );
        // An ordinary module is not a display assist.
        let err = engine
            .execute("display.set", &json!({"module": mods.plain, "patch": {}}))
            .expect_err("plain module");
        assert!(
            matches!(err, CommandError::BadParam { ref key, .. } if key == "module"),
            "{err}"
        );
        // A no-history module without the assist flag is not one either.
        let err = engine
            .execute(
                "display.set",
                &json!({"module": mods.no_stack, "patch": {}}),
            )
            .expect_err("no-stack module");
        assert!(
            matches!(err, CommandError::BadParam { ref key, .. } if key == "module"),
            "{err}"
        );
    }

    #[test]
    fn assist_edits_touch_no_history_and_emit_display_changed() {
        let mods = flag_modules();
        let mut engine = open_draft();
        let seen = watch(&mut engine);
        // History is untouched from zero.
        engine
            .execute(
                "display.set",
                &json!({"module": mods.assist, "patch": {"upper": {"type": "float", "value": 90.0}}}),
            )
            .expect("set runs");
        assert_eq!(engine.photo_len("a"), Some(1));
        assert_eq!(engine.photo_len("b"), Some(1));
        assert_eq!(
            seen.borrow().as_slice(),
            [Event::DisplayChanged {
                module: mods.assist.clone()
            }]
        );
        // The entry merges: the unmentioned parameter survives.
        engine
            .execute(
                "display.set",
                &json!({"module": mods.assist, "enabled": false, "patch": {"lower": {"type": "float", "value": -6.0}}}),
            )
            .expect("second set runs");
        let entry = engine.display_aux_for(&mods.assist).expect("entry");
        assert!(!entry.enabled);
        assert_eq!(entry.params.get("upper"), Some(&SettingValue::Float(90.0)));
        assert_eq!(entry.params.get("lower"), Some(&SettingValue::Float(-6.0)));
        // Still no history, and the entry is shared across photos.
        assert_eq!(engine.photo_len("a"), Some(1));
        assert_eq!(engine.photo_len("b"), Some(1));
        assert_eq!(engine.display_aux().len(), 1);
        // History still untouched after a photo already has edits.
        engine.set_param_lookup(|_| Some(ParamsDesc::unset()));
        engine
            .execute(
                "develop.set",
                &json!({"ids": ["a"], "module": "mod_a", "patch": {}}),
            )
            .expect("edit runs");
        assert_eq!(engine.photo_len("a"), Some(2));
        engine
            .execute("display.set", &json!({"module": mods.assist, "patch": {}}))
            .expect("empty patch runs");
        assert_eq!(engine.photo_len("a"), Some(2));
        assert_eq!(engine.photo_len("b"), Some(1));
    }

    #[test]
    fn photo_edits_refuse_no_history_stack_modules() {
        let mods = flag_modules();
        let mut engine = open_draft();
        engine.set_param_lookup(|_| Some(ParamsDesc::unset()));
        for module in [mods.assist.as_str(), mods.no_stack.as_str()] {
            let err = engine
                .execute(
                    "develop.set",
                    &json!({"ids": ["a"], "module": module, "patch": {}}),
                )
                .expect_err("must refuse");
            assert!(
                matches!(err, CommandError::BadParam { ref key, .. } if key == "module"),
                "{module}: {err}"
            );
            assert_eq!(engine.photo_len("a"), Some(1));
        }
        // Drag updates refuse the same way.
        engine
            .execute("develop.beginInteraction", &json!({"id": "a"}))
            .expect("begin runs");
        let err = engine
            .execute(
                "develop.updateInteraction",
                &json!({"id": "a", "module": mods.assist, "patch": {}}),
            )
            .expect_err("drag must refuse");
        assert!(
            matches!(err, CommandError::BadParam { ref key, .. } if key == "module"),
            "{err}"
        );
        assert_eq!(engine.photo_len("a"), Some(1));
    }

    #[test]
    fn aux_rows_round_trip_and_misshapen_rows_fall_back() {
        use std::collections::BTreeMap;

        use crate::engine::DisplayAuxEntry;
        let mut entries = BTreeMap::new();
        entries.insert(
            "assist".to_owned(),
            DisplayAuxEntry {
                enabled: false,
                params: BTreeMap::from([("upper".to_owned(), SettingValue::Float(90.0))]),
            },
        );
        let json = super::encode_aux(&entries).expect("encodes");
        assert_eq!(super::decode_aux(&json), Some(entries));
        assert_eq!(super::decode_aux(""), None);
        assert_eq!(super::decode_aux("{oops"), None);
        assert_eq!(super::decode_aux("[1,2]"), None);
        assert_eq!(super::decode_aux("{}"), Some(BTreeMap::new()));
    }
}
