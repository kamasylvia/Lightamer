// SPDX-License-Identifier: GPL-3.0-or-later
//! The `develop.*` commands: per-photo edits and the drag-merge interaction.
//!
//! Each mutating command commits exactly one history step per photo it
//! touches, labelled with the command id. Patch parameters name settings
//! values in the tagged wire form ([`SettingValue`][lightamer_history::SettingValue]):
//! `{"p_bool": {"type": "bool", "value": true}}`.

use std::sync::Arc;

use lightamer_history::{
    BatchAdjustments, MergeSelection, ModuleInstance, ModuleParams, ModuleRef, PhotoSettings,
    SettingValue, merge_adjustments,
};
use lightamer_iop_traits::ModuleFlags;
use serde_json::{Map, Value, json};

use crate::command::{
    self, CommandSpec, Outcome, ParamKind, ParamSpec, RunCtx, enabled_opt, id_req, ids_req,
    multi_opt, patch_req, text_req,
};
use crate::engine::Engine;
use crate::error::CommandError;

/// The `develop.*` specs, in command-id order.
pub(crate) static SPECS: &[CommandSpec] = &[
    CommandSpec {
        id: "develop.set",
        summary: "Sets one module instance's parameters on photos, one step each.",
        params: &[
            ParamSpec {
                name: "ids",
                kind: ParamKind::PhotoIds,
                required: true,
                doc: "The photos to change.",
            },
            ParamSpec {
                name: "module",
                kind: ParamKind::Text,
                required: true,
                doc: "The module id; must resolve in the registry.",
            },
            ParamSpec {
                name: "patch",
                kind: ParamKind::Patch,
                required: true,
                doc: "Parameter names to tagged setting values.",
            },
            ParamSpec {
                name: "multi",
                kind: ParamKind::Integer,
                required: false,
                doc: "Multi-instance index (default 0).",
            },
            ParamSpec {
                name: "enabled",
                kind: ParamKind::Flag,
                required: false,
                doc: "The instance switch (default keeps or enables).",
            },
            ParamSpec {
                name: "blend",
                kind: ParamKind::Object,
                required: false,
                doc: "Blend: {\"opacity\": 0-100, \"mode\": name}; null clears, absent keys keep.",
            },
            ParamSpec {
                name: "mask",
                kind: ParamKind::Object,
                required: false,
                doc: "Drawn mask: {\"shapes\": [...]}; null clears, absent keeps.",
            },
        ],
        needs_session: true,
        enabled: command::always,
        run: run_set,
    },
    CommandSpec {
        id: "develop.reset",
        summary: "Resets photos to default settings, one step each.",
        params: &[ParamSpec {
            name: "ids",
            kind: ParamKind::PhotoIds,
            required: true,
            doc: "The photos to reset.",
        }],
        needs_session: true,
        enabled: command::always,
        run: run_reset,
    },
    CommandSpec {
        id: "develop.copy",
        summary: "Copies one photo's adjustments into the clipboard.",
        params: &[ParamSpec {
            name: "id",
            kind: ParamKind::Text,
            required: true,
            doc: "The photo to copy from.",
        }],
        needs_session: true,
        enabled: command::always,
        run: run_copy,
    },
    CommandSpec {
        id: "develop.paste",
        summary: "Pastes the clipboard adjustments onto photos, one step each.",
        params: &[ParamSpec {
            name: "ids",
            kind: ParamKind::PhotoIds,
            required: true,
            doc: "The photos to paste onto.",
        }],
        needs_session: true,
        enabled: command::always,
        run: run_paste,
    },
    CommandSpec {
        id: "develop.merge",
        summary: "Merges selected clipboard adjustments onto photos, one step each.",
        params: &[
            ParamSpec {
                name: "ids",
                kind: ParamKind::PhotoIds,
                required: true,
                doc: "The photos to merge onto.",
            },
            ParamSpec {
                name: "selection",
                kind: ParamKind::Selection,
                required: false,
                doc: "Modules (`module`) or parameters (`module.param`); absent means all modules.",
            },
        ],
        needs_session: true,
        enabled: command::always,
        run: run_merge,
    },
    CommandSpec {
        id: "develop.sync",
        summary: "Syncs selected adjustments from one photo onto photos, one step each.",
        params: &[
            ParamSpec {
                name: "id",
                kind: ParamKind::Text,
                required: true,
                doc: "The photo to sync from.",
            },
            ParamSpec {
                name: "ids",
                kind: ParamKind::PhotoIds,
                required: true,
                doc: "The photos to sync onto.",
            },
            ParamSpec {
                name: "selection",
                kind: ParamKind::Selection,
                required: false,
                doc: "Modules (`module`) or parameters (`module.param`); absent means all modules.",
            },
        ],
        needs_session: true,
        enabled: command::always,
        run: run_sync,
    },
    CommandSpec {
        id: "develop.beginInteraction",
        summary: "Starts a drag-merge interaction on one photo.",
        params: &[ParamSpec {
            name: "id",
            kind: ParamKind::Text,
            required: true,
            doc: "The photo being dragged.",
        }],
        needs_session: true,
        enabled: command::always,
        run: run_begin,
    },
    CommandSpec {
        id: "develop.updateInteraction",
        summary: "Replaces the live value mid-interaction (no step yet).",
        params: &[
            ParamSpec {
                name: "id",
                kind: ParamKind::Text,
                required: true,
                doc: "The photo being dragged.",
            },
            ParamSpec {
                name: "module",
                kind: ParamKind::Text,
                required: true,
                doc: "The module id; must resolve in the registry.",
            },
            ParamSpec {
                name: "patch",
                kind: ParamKind::Patch,
                required: true,
                doc: "Parameter names to tagged setting values.",
            },
            ParamSpec {
                name: "multi",
                kind: ParamKind::Integer,
                required: false,
                doc: "Multi-instance index (default 0).",
            },
            ParamSpec {
                name: "enabled",
                kind: ParamKind::Flag,
                required: false,
                doc: "The instance switch (default keeps or enables).",
            },
            ParamSpec {
                name: "blend",
                kind: ParamKind::Object,
                required: false,
                doc: "Blend: {\"opacity\": 0-100, \"mode\": name}; null clears, absent keys keep.",
            },
            ParamSpec {
                name: "mask",
                kind: ParamKind::Object,
                required: false,
                doc: "Drawn mask: {\"shapes\": [...]}; null clears, absent keeps.",
            },
        ],
        needs_session: true,
        enabled: command::always,
        run: run_update,
    },
    CommandSpec {
        id: "develop.endInteraction",
        summary: "Ends the interaction, committing the live value as one step.",
        params: &[ParamSpec {
            name: "id",
            kind: ParamKind::Text,
            required: true,
            doc: "The photo being dragged.",
        }],
        needs_session: true,
        enabled: command::always,
        run: run_end,
    },
    CommandSpec {
        id: "develop.cancelInteraction",
        summary: "Abandons the interaction, restoring the pre-drag settings.",
        params: &[ParamSpec {
            name: "id",
            kind: ParamKind::Text,
            required: true,
            doc: "The photo being dragged.",
        }],
        needs_session: true,
        enabled: command::always,
        run: run_cancel,
    },
];

/// Parses one patch object into typed values, keyed by parameter name.
pub(crate) fn parse_patch(
    cmd: &str,
    patch: &Map<String, Value>,
) -> Result<Vec<(String, SettingValue)>, CommandError> {
    let mut out = Vec::with_capacity(patch.len());
    for (name, raw) in patch {
        let value: SettingValue =
            serde_json::from_value(raw.clone()).map_err(|err| CommandError::BadParam {
                cmd: cmd.to_owned(),
                key: format!("patch.{name}"),
                reason: format!("must be a tagged setting value ({err})"),
            })?;
        out.push((name.clone(), value));
    }
    Ok(out)
}

/// How one `develop.set` call treats the blend setting: the `blend` command
/// key is absent (keep), explicit `null` (clear back to no blending), or an
/// object (store). The object carries a required number field, `opacity`,
/// and an optional `mode` name; a patch without `mode` keeps the mode the
/// instance already stores.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum BlendPatch {
    /// No `blend` key: keep the stored setting.
    Keep,
    /// Explicit `null`: clear back to no blending.
    Clear,
    /// Validated settings to store; `mode_given` records whether the patch
    /// named a mode (an explicit `"normal2"` resets, an absent one keeps).
    Set {
        settings: lightamer_blend::BlendSettings,
        mode_given: bool,
    },
}

/// The twelve wire names a `blend.mode` may carry, computed from the enum's
/// serde spelling: the enum is the single source, the engine keeps no table.
fn blend_mode_names() -> String {
    lightamer_blend::BlendMode::ALL
        .iter()
        .filter_map(|mode| match serde_json::to_value(mode) {
            Ok(Value::String(name)) => Some(name),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Parses the optional `blend` command key (see [`BlendPatch`]).
fn parse_blend(cmd: &str, params: &Map<String, Value>) -> Result<BlendPatch, CommandError> {
    let bad = |reason: String| CommandError::BadParam {
        cmd: cmd.to_owned(),
        key: "blend".to_owned(),
        reason,
    };
    let Some(raw) = params.get("blend") else {
        return Ok(BlendPatch::Keep);
    };
    if raw.is_null() {
        return Ok(BlendPatch::Clear);
    }
    let Value::Object(obj) = raw else {
        return Err(bad(
            "must be {\"opacity\": number, \"mode\": name} or null".to_owned()
        ));
    };
    if let Some(key) = obj.keys().find(|key| *key != "opacity" && *key != "mode") {
        return Err(bad(format!(
            "unknown field \"{key}\"; allowed keys are \"opacity\" and \"mode\""
        )));
    }
    let Some(opacity) = obj.get("opacity") else {
        return Err(bad("must carry a number field \"opacity\"".to_owned()));
    };
    let Some(number) = opacity.as_f64() else {
        return Err(bad("opacity must be a number".to_owned()));
    };
    let mode = match obj.get("mode") {
        None => None,
        Some(raw_mode) => Some(
            serde_json::from_value::<lightamer_blend::BlendMode>(raw_mode.clone())
                .map_err(|_| bad(format!("mode must be one of: {}", blend_mode_names())))?,
        ),
    };
    let mut settings = lightamer_blend::BlendSettings::checked(number)
        .map_err(|_| bad("blend opacity outside 0-100".to_owned()))?;
    if let Some(mode) = mode {
        settings.mode = mode;
    }
    Ok(BlendPatch::Set {
        settings,
        mode_given: mode.is_some(),
    })
}

/// How one `develop.set` call treats the drawn mask: absent (keep), explicit
/// `null` (clear), or an object (store). A stored mask without a blend makes
/// the instance blend at 100 percent, so a mask always has a mixing factor.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum MaskPatch {
    /// No `mask` key: keep the stored mask.
    Keep,
    /// Explicit `null`: drop the drawn mask, keep the blend settings.
    Clear,
    /// Validated mask to store.
    Set(lightamer_blend::MaskSpec),
}

/// Parses the optional `mask` command key (see [`MaskPatch`]).
fn parse_mask(cmd: &str, params: &Map<String, Value>) -> Result<MaskPatch, CommandError> {
    let bad = |reason: String| CommandError::BadParam {
        cmd: cmd.to_owned(),
        key: "mask".to_owned(),
        reason,
    };
    let Some(raw) = params.get("mask") else {
        return Ok(MaskPatch::Keep);
    };
    if raw.is_null() {
        return Ok(MaskPatch::Clear);
    }
    let spec: lightamer_blend::MaskSpec = serde_json::from_value(raw.clone())
        .map_err(|err| bad(format!("not a mask spec: {err}")))?;
    spec.validate()
        .map_err(|_| bad("mask is not renderable".to_owned()))?;
    Ok(MaskPatch::Set(spec))
}

/// Resolves the module id and validates the patch values against its declared
/// fields (undeclared names pass through; an undescribed module takes all).
/// Modules flagged `NO_HISTORY_STACK` are refused outright: they never sit
/// on a photo stack (display assists go through `display.set` instead).
/// A `blend` set/clear on a module without [`ModuleFlags::BLEND`] is
/// refused: blending is a pipe step only BLEND modules declare.
#[expect(clippy::too_many_arguments)] // one validation seam; a params struct would only rename these
fn checked_instance(
    engine: &Engine,
    cmd: &str,
    module: &str,
    multi: u32,
    enabled: Option<bool>,
    patch: &[(String, SettingValue)],
    blend: &BlendPatch,
    mask: &MaskPatch,
) -> Result<ModuleInstance, CommandError> {
    if engine
        .flags_for(module)
        .is_some_and(|flags| flags.contains(ModuleFlags::NO_HISTORY_STACK))
    {
        return Err(CommandError::BadParam {
            cmd: cmd.to_owned(),
            key: "module".to_owned(),
            reason: format!("module '{module}' never sits on a photo history stack"),
        });
    }
    let Some(desc) = engine.params_for(module) else {
        return Err(CommandError::BadParam {
            cmd: cmd.to_owned(),
            key: "module".to_owned(),
            reason: format!("unknown module '{module}'"),
        });
    };
    let supports_blend = engine
        .flags_for(module)
        .is_some_and(|flags| flags.contains(ModuleFlags::BLEND));
    if !supports_blend && !matches!(blend, BlendPatch::Keep) {
        return Err(CommandError::BadParam {
            cmd: cmd.to_owned(),
            key: "blend".to_owned(),
            reason: format!("module '{module}' declares no blending"),
        });
    }
    if !supports_blend && !matches!(mask, MaskPatch::Keep) {
        return Err(CommandError::BadParam {
            cmd: cmd.to_owned(),
            key: "mask".to_owned(),
            reason: format!("module '{module}' declares no blending"),
        });
    }
    let mut blend_settings = match blend {
        BlendPatch::Set { settings, .. } => Some(settings.clone()),
        BlendPatch::Keep | BlendPatch::Clear => None,
    };
    match mask {
        MaskPatch::Keep => {}
        MaskPatch::Clear => {
            if let Some(settings) = &mut blend_settings {
                settings.mask = None;
            }
        }
        MaskPatch::Set(spec) => {
            let settings = blend_settings.get_or_insert(lightamer_blend::BlendSettings {
                opacity: 100.0,
                mode: lightamer_blend::BlendMode::Normal2,
                mask: None,
            });
            settings.mask = Some(spec.clone());
        }
    }
    let instance = ModuleInstance {
        module: module.to_owned(),
        multi,
        name: None,
        enabled: enabled.unwrap_or(true),
        params: patch.iter().cloned().collect(),
        blend: blend_settings,
    };
    instance
        .validate(desc)
        .map_err(|err| CommandError::BadParam {
            cmd: cmd.to_owned(),
            key: "patch".to_owned(),
            reason: err.to_string(),
        })?;
    Ok(instance)
}

/// Merges one validated instance over `current`: named parameters overwrite,
/// unmentioned ones survive, the switch applies only when given, and the
/// blend setting follows its [`BlendPatch`] (keep, clear, or store).
pub(crate) fn merged_settings(
    current: &PhotoSettings,
    module: &str,
    multi: u32,
    enabled: Option<bool>,
    patch: &[(String, SettingValue)],
    blend: &BlendPatch,
    mask: &MaskPatch,
) -> PhotoSettings {
    let mut next = current.clone();
    let mut instance = next
        .instances
        .get(module, multi)
        .cloned()
        .unwrap_or_else(|| ModuleInstance {
            module: module.to_owned(),
            multi,
            name: None,
            enabled: true,
            params: std::collections::BTreeMap::new(),
            blend: None,
        });
    for (name, value) in patch {
        instance.params.insert(name.clone(), value.clone());
    }
    if let Some(flag) = enabled {
        instance.enabled = flag;
    }
    match blend {
        BlendPatch::Keep => {}
        BlendPatch::Clear => instance.blend = None,
        BlendPatch::Set {
            settings,
            mode_given,
        } => {
            let mut settings = settings.clone();
            // An opacity-only patch keeps the drawn mask and the mode the
            // instance already carries; clearing or changing either takes
            // an explicit key.
            if matches!(mask, MaskPatch::Keep) {
                settings.mask = instance.blend.as_ref().and_then(|old| old.mask.clone());
            }
            if !mode_given && let Some(old) = &instance.blend {
                settings.mode = old.mode;
            }
            instance.blend = Some(settings);
        }
    }
    match mask {
        MaskPatch::Keep => {}
        MaskPatch::Clear => {
            if let Some(settings) = &mut instance.blend {
                settings.mask = None;
            }
        }
        MaskPatch::Set(spec) => {
            let settings = instance
                .blend
                .get_or_insert(lightamer_blend::BlendSettings {
                    opacity: 100.0,
                    mode: lightamer_blend::BlendMode::Normal2,
                    mask: None,
                });
            settings.mask = Some(spec.clone());
        }
    }
    next.instances.upsert(instance);
    next
}

/// Extracts the shared `set`/`update` arguments: module, multi, switch, patch, blend.
pub(crate) struct SetArgs {
    pub(crate) module: String,
    pub(crate) multi: u32,
    pub(crate) enabled: Option<bool>,
    pub(crate) patch: Vec<(String, SettingValue)>,
    pub(crate) blend: BlendPatch,
    pub(crate) mask: MaskPatch,
}

pub(crate) fn set_args(
    engine: &Engine,
    cmd: &str,
    params: &Map<String, Value>,
) -> Result<SetArgs, CommandError> {
    let module = text_req(cmd, params, "module")?;
    let multi = multi_opt(cmd, params)?;
    let enabled = enabled_opt(cmd, params)?;
    let raw_patch = patch_req(cmd, params)?;
    let patch = parse_patch(cmd, &raw_patch)?;
    let blend = parse_blend(cmd, params)?;
    let mask = parse_mask(cmd, params)?;
    if matches!(blend, BlendPatch::Clear) && matches!(mask, MaskPatch::Set(_)) {
        return Err(CommandError::BadParam {
            cmd: cmd.to_owned(),
            key: "mask".to_owned(),
            reason: "a cleared blend cannot carry a drawn mask".to_owned(),
        });
    }
    checked_instance(engine, cmd, &module, multi, enabled, &patch, &blend, &mask)?;
    Ok(SetArgs {
        module,
        multi,
        enabled,
        patch,
        blend,
        mask,
    })
}

/// Parses the optional `selection` param shared by `develop.sync` and
/// `develop.merge`: absent (`None`) means every source module; otherwise
/// every entry is `module` (whole instances) or `module.param` (named
/// parameters), one grain per call, multi-instance index always 0. Unknown
/// modules and — on descriptors that declare fields — unknown parameters are
/// parameter errors; undescribed modules take any parameter name, like
/// [`checked_instance`].
pub(crate) fn parse_selection(
    engine: &Engine,
    cmd: &str,
    params: &Map<String, Value>,
) -> Result<Option<MergeSelection>, CommandError> {
    let bad = |reason: String| CommandError::BadParam {
        cmd: cmd.to_owned(),
        key: "selection".to_owned(),
        reason,
    };
    let Some(raw) = params.get("selection") else {
        return Ok(None);
    };
    let Value::Array(entries) = raw else {
        return Err(bad("selection wants an array of strings".to_owned()));
    };
    if entries.is_empty() {
        return Err(bad("selection names nothing".to_owned()));
    }
    let mut texts = Vec::with_capacity(entries.len());
    for entry in entries {
        let Some(text) = entry.as_str() else {
            return Err(bad("selection wants an array of strings".to_owned()));
        };
        if text.is_empty() {
            return Err(bad("selection holds an empty entry".to_owned()));
        }
        texts.push(text);
    }
    let param_grain = texts.iter().any(|text| text.contains('.'));
    let module_grain = texts.iter().any(|text| !text.contains('.'));
    if param_grain && module_grain {
        return Err(bad(
            "selection mixes module and module.param entries; pick one grain".to_owned(),
        ));
    }
    let mut modules: Vec<ModuleRef> = Vec::new();
    let mut by_module: Vec<ModuleParams> = Vec::new();
    for text in texts {
        let Some((module, param)) = text.split_once('.') else {
            check_selection_module(engine, cmd, text)?;
            modules.push(ModuleRef {
                module: text.to_owned(),
                multi: 0,
            });
            continue;
        };
        if module.is_empty() {
            return Err(bad(format!("selection entry '{text}' names no module")));
        }
        if param.is_empty() || param.contains('.') {
            return Err(bad(format!("selection entry '{text}' is not module.param")));
        }
        check_selection_module(engine, cmd, module)?;
        check_selection_param(engine, cmd, module, param)?;
        match by_module.iter_mut().find(|entry| entry.module == module) {
            Some(entry) => entry.params.push(param.to_owned()),
            None => by_module.push(ModuleParams {
                module: module.to_owned(),
                multi: 0,
                params: vec![param.to_owned()],
            }),
        }
    }
    if param_grain {
        return Ok(Some(MergeSelection::Params(by_module)));
    }
    Ok(Some(MergeSelection::Modules(modules)))
}

/// Resolves one selection module id against the registry.
fn check_selection_module(engine: &Engine, cmd: &str, module: &str) -> Result<(), CommandError> {
    if engine.params_for(module).is_none() {
        return Err(CommandError::BadParam {
            cmd: cmd.to_owned(),
            key: "selection".to_owned(),
            reason: format!("unknown module '{module}'"),
        });
    }
    Ok(())
}

/// Resolves one selection parameter against its module's declared fields.
/// Modules without declared fields take any name (see [`checked_instance`]).
fn check_selection_param(
    engine: &Engine,
    cmd: &str,
    module: &str,
    param: &str,
) -> Result<(), CommandError> {
    let known = engine
        .params_for(module)
        .and_then(|desc| desc.fields)
        .is_none_or(|fields| fields.iter().any(|field| field.name == param));
    if !known {
        return Err(CommandError::BadParam {
            cmd: cmd.to_owned(),
            key: "selection".to_owned(),
            reason: format!("unknown parameter '{module}.{param}'"),
        });
    }
    Ok(())
}

/// The implied selection when `selection` is absent: every instance the
/// source holds (target-only instances survive, unlike `develop.paste`).
pub(crate) fn full_selection(source: &PhotoSettings) -> MergeSelection {
    MergeSelection::Modules(
        source
            .instances
            .iter()
            .map(|instance| ModuleRef {
                module: instance.module.clone(),
                multi: instance.multi,
            })
            .collect(),
    )
}

fn run_set(
    engine: &mut Engine,
    params: &Map<String, Value>,
    ctx: &mut RunCtx,
) -> Result<Outcome, CommandError> {
    const CMD: &str = "develop.set";
    if engine.has_real_session() {
        return crate::real::develop_set(engine, params, ctx);
    }
    let ids = ids_req(CMD, params)?;
    let args = set_args(engine, CMD, params)?;
    for id in &ids {
        if !engine.state().photos_contains(id) {
            return Err(CommandError::NoPhoto {
                cmd: CMD.to_owned(),
                photo: id.clone(),
            });
        }
    }
    for id in &ids {
        let Some(stack) = engine.stack_mut(id) else {
            continue;
        };
        let Some(current) = stack.current().cloned() else {
            continue;
        };
        let next = merged_settings(
            &current,
            &args.module,
            args.multi,
            args.enabled,
            &args.patch,
            &args.blend,
            &args.mask,
        );
        stack.commit(CMD, Arc::new(next));
        if let Some(event) = engine.photo_event(id) {
            ctx.emit(event);
        }
    }
    Ok(json!({"updated": ids.len()}))
}

fn run_reset(
    engine: &mut Engine,
    params: &Map<String, Value>,
    ctx: &mut RunCtx,
) -> Result<Outcome, CommandError> {
    const CMD: &str = "develop.reset";
    if engine.has_real_session() {
        return crate::real::develop_reset(engine, params, ctx);
    }
    let ids = ids_req(CMD, params)?;
    for id in &ids {
        if !engine.state().photos_contains(id) {
            return Err(CommandError::NoPhoto {
                cmd: CMD.to_owned(),
                photo: id.clone(),
            });
        }
    }
    for id in &ids {
        if let Some(stack) = engine.stack_mut(id) {
            stack.commit(CMD, Arc::new(PhotoSettings::default()));
        }
        if let Some(event) = engine.photo_event(id) {
            ctx.emit(event);
        }
    }
    Ok(json!({"reset": ids.len()}))
}

fn run_copy(
    engine: &mut Engine,
    params: &Map<String, Value>,
    ctx: &mut RunCtx,
) -> Result<Outcome, CommandError> {
    const CMD: &str = "develop.copy";
    if engine.has_real_session() {
        return crate::real::develop_copy(engine, params, ctx);
    }
    let id = id_req(CMD, params)?;
    let Some(current) = engine.photo_settings(&id) else {
        return Err(CommandError::NoPhoto {
            cmd: CMD.to_owned(),
            photo: id,
        });
    };
    let batch = BatchAdjustments::from_settings(&current);
    let modules = batch.instances.len();
    *engine.clipboard_mut() = Some(batch);
    ctx.emit(crate::event::Event::ClipboardChanged);
    Ok(json!({"modules": modules}))
}

fn run_paste(
    engine: &mut Engine,
    params: &Map<String, Value>,
    ctx: &mut RunCtx,
) -> Result<Outcome, CommandError> {
    const CMD: &str = "develop.paste";
    if engine.has_real_session() {
        return crate::real::develop_paste(engine, params, ctx);
    }
    let ids = ids_req(CMD, params)?;
    let Some(batch) = engine.clipboard_mut().clone() else {
        return Err(CommandError::EmptyClipboard {
            cmd: CMD.to_owned(),
        });
    };
    for id in &ids {
        if !engine.state().photos_contains(id) {
            return Err(CommandError::NoPhoto {
                cmd: CMD.to_owned(),
                photo: id.clone(),
            });
        }
    }
    // Same per-photo shape as `lightamer_history::apply_batch` (replace the
    // instances, keep the photo's own process), applied through the map.
    for id in &ids {
        if let Some(stack) = engine.stack_mut(id)
            && let Some(current) = stack.current().cloned()
        {
            let next = PhotoSettings {
                format_version: current.format_version,
                process: current.process,
                instances: batch.instances.clone(),
            };
            stack.commit(CMD, Arc::new(next));
        }
        if let Some(event) = engine.photo_event(id) {
            ctx.emit(event);
        }
    }
    Ok(json!({"pasted": ids.len()}))
}

fn run_sync(
    engine: &mut Engine,
    params: &Map<String, Value>,
    ctx: &mut RunCtx,
) -> Result<Outcome, CommandError> {
    const CMD: &str = "develop.sync";
    if engine.has_real_session() {
        return crate::real::develop_sync(engine, params, ctx);
    }
    let source_id = id_req(CMD, params)?;
    let ids = ids_req(CMD, params)?;
    let parsed = parse_selection(engine, CMD, params)?;
    let Some(source) = engine.photo_settings(&source_id) else {
        return Err(CommandError::NoPhoto {
            cmd: CMD.to_owned(),
            photo: source_id,
        });
    };
    for id in &ids {
        if !engine.state().photos_contains(id) {
            return Err(CommandError::NoPhoto {
                cmd: CMD.to_owned(),
                photo: id.clone(),
            });
        }
    }
    let selection = parsed.unwrap_or_else(|| full_selection(&source));
    for id in &ids {
        if let Some(stack) = engine.stack_mut(id)
            && let Some(current) = stack.current().cloned()
        {
            let next = merge_adjustments(&current, &source, &selection);
            stack.commit(CMD, Arc::new(next));
        }
        if let Some(event) = engine.photo_event(id) {
            ctx.emit(event);
        }
    }
    Ok(json!({"synced": ids.len()}))
}

fn run_merge(
    engine: &mut Engine,
    params: &Map<String, Value>,
    ctx: &mut RunCtx,
) -> Result<Outcome, CommandError> {
    const CMD: &str = "develop.merge";
    if engine.has_real_session() {
        return crate::real::develop_merge(engine, params, ctx);
    }
    let ids = ids_req(CMD, params)?;
    let parsed = parse_selection(engine, CMD, params)?;
    let Some(batch) = engine.clipboard_mut().clone() else {
        return Err(CommandError::EmptyClipboard {
            cmd: CMD.to_owned(),
        });
    };
    for id in &ids {
        if !engine.state().photos_contains(id) {
            return Err(CommandError::NoPhoto {
                cmd: CMD.to_owned(),
                photo: id.clone(),
            });
        }
    }
    // The merge only reads the source's instances; the format and process
    // versions below never reach any target (each keeps its own).
    let source = PhotoSettings {
        instances: batch.instances.clone(),
        ..PhotoSettings::default()
    };
    let selection = parsed.unwrap_or_else(|| full_selection(&source));
    for id in &ids {
        if let Some(stack) = engine.stack_mut(id)
            && let Some(current) = stack.current().cloned()
        {
            let next = merge_adjustments(&current, &source, &selection);
            stack.commit(CMD, Arc::new(next));
        }
        if let Some(event) = engine.photo_event(id) {
            ctx.emit(event);
        }
    }
    Ok(json!({"merged": ids.len()}))
}

fn run_begin(
    engine: &mut Engine,
    params: &Map<String, Value>,
    ctx: &mut RunCtx,
) -> Result<Outcome, CommandError> {
    const CMD: &str = "develop.beginInteraction";
    if engine.has_real_session() {
        return crate::real::develop_begin(engine, params, ctx);
    }
    let id = id_req(CMD, params)?;
    let Some(stack) = engine.stack_mut(&id) else {
        return Err(CommandError::NoPhoto {
            cmd: CMD.to_owned(),
            photo: id,
        });
    };
    // The step the interaction eventually commits is labelled with the
    // command that commits it, `develop.endInteraction`.
    stack.begin_interaction("develop.endInteraction");
    Ok(Value::Null)
}

fn run_update(
    engine: &mut Engine,
    params: &Map<String, Value>,
    ctx: &mut RunCtx,
) -> Result<Outcome, CommandError> {
    const CMD: &str = "develop.updateInteraction";
    if engine.has_real_session() {
        return crate::real::develop_update(engine, params, ctx);
    }
    let id = id_req(CMD, params)?;
    let args = set_args(engine, CMD, params)?;
    let Some(stack) = engine.stack_mut(&id) else {
        return Err(CommandError::NoPhoto {
            cmd: CMD.to_owned(),
            photo: id,
        });
    };
    if !stack.is_interaction_open() {
        return Err(CommandError::NoInteraction {
            cmd: CMD.to_owned(),
            photo: id,
        });
    }
    let live = stack
        .current()
        .cloned()
        .unwrap_or_else(|| Arc::new(PhotoSettings::default()));
    let next = merged_settings(
        &live,
        &args.module,
        args.multi,
        args.enabled,
        &args.patch,
        &args.blend,
        &args.mask,
    );
    stack.update_interaction(Arc::new(next));
    if let Some(event) = engine.photo_event(&id) {
        ctx.emit(event);
    }
    Ok(Value::Null)
}

fn run_end(
    engine: &mut Engine,
    params: &Map<String, Value>,
    ctx: &mut RunCtx,
) -> Result<Outcome, CommandError> {
    const CMD: &str = "develop.endInteraction";
    if engine.has_real_session() {
        return crate::real::develop_end(engine, params, ctx);
    }
    let id = id_req(CMD, params)?;
    let Some(stack) = engine.stack_mut(&id) else {
        return Err(CommandError::NoPhoto {
            cmd: CMD.to_owned(),
            photo: id,
        });
    };
    let before = stack.len();
    stack.end_interaction();
    // Ending without an open interaction (or without a change) commits
    // nothing and succeeds, mirroring upstream's end-of-drag.
    if stack.len() != before
        && let Some(event) = engine.photo_event(&id)
    {
        ctx.emit(event);
    }
    Ok(Value::Null)
}

fn run_cancel(
    engine: &mut Engine,
    params: &Map<String, Value>,
    ctx: &mut RunCtx,
) -> Result<Outcome, CommandError> {
    const CMD: &str = "develop.cancelInteraction";
    if engine.has_real_session() {
        return crate::real::develop_cancel(engine, params, ctx);
    }
    let id = id_req(CMD, params)?;
    let Some(stack) = engine.stack_mut(&id) else {
        return Err(CommandError::NoPhoto {
            cmd: CMD.to_owned(),
            photo: id,
        });
    };
    let before = stack.current().cloned();
    stack.cancel_interaction();
    // Cancelling without an open interaction changes nothing and succeeds.
    if stack.current().cloned() != before
        && let Some(event) = engine.photo_event(&id)
    {
        ctx.emit(event);
    }
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use lightamer_history::SettingValue;
    use lightamer_iop_traits::{ModuleFlags, ParamField, ParamType, ParamsDesc};
    use serde_json::{Value, json};

    use crate::engine::Engine;
    use crate::error::CommandError;

    /// A draft whose lookup accepts every module id undescribed (like the
    /// current registry stubs): patch plumbing without registry coupling.
    fn open_draft() -> Engine {
        let mut engine = Engine::open_draft(["a", "b"]);
        engine.set_param_lookup(|_| Some(ParamsDesc::unset()));
        engine
    }

    fn set_params(module: &str, patch: &Value) -> Value {
        json!({"ids": ["a"], "module": module, "patch": patch})
    }

    #[test]
    fn set_commits_one_labelled_step_and_merges_params() {
        let mut engine = open_draft();
        let out = engine
            .execute(
                "develop.set",
                &set_params("mod_a", &json!({"p_bool": {"type": "bool", "value": true}})),
            )
            .expect("set runs");
        assert_eq!(out, json!({"updated": 1}));
        assert_eq!(engine.photo_len("a"), Some(2));
        assert_eq!(
            engine.photo_labels("a"),
            Some(vec!["import".to_owned(), "develop.set".to_owned()])
        );
        let settings = engine.photo_settings("a").expect("snapshot");
        let instance = settings.instances.get("mod_a", 0).expect("instance");
        assert_eq!(
            instance.params.get("p_bool"),
            Some(&SettingValue::Bool(true))
        );
        assert!(instance.enabled);
        // A second call merges: the unmentioned parameter survives.
        engine
            .execute(
                "develop.set",
                &set_params("mod_a", &json!({"p_num": {"type": "float", "value": 1.5}})),
            )
            .expect("second set runs");
        let settings = engine.photo_settings("a").expect("snapshot");
        let instance = settings.instances.get("mod_a", 0).expect("instance");
        assert_eq!(instance.params.len(), 2);
        assert_eq!(
            instance.params.get("p_bool"),
            Some(&SettingValue::Bool(true))
        );
    }

    #[test]
    fn set_honors_multi_and_enabled() {
        let mut engine = open_draft();
        engine
            .execute(
                "develop.set",
                &json!({"ids": ["a"], "module": "mod_a", "multi": 2, "enabled": false, "patch": {}}),
            )
            .expect("set runs");
        let settings = engine.photo_settings("a").expect("snapshot");
        let instance = settings.instances.get("mod_a", 2).expect("instance");
        assert!(!instance.enabled);
        assert!(settings.instances.get("mod_a", 0).is_none());
    }

    #[test]
    fn set_dedupes_repeated_ids_to_one_step() {
        let mut engine = open_draft();
        engine
            .execute(
                "develop.set",
                &json!({"ids": ["a", "a"], "module": "mod_a", "patch": {}}),
            )
            .expect("set runs");
        assert_eq!(engine.photo_len("a"), Some(2));
    }

    #[test]
    fn set_rejects_an_unknown_module() {
        let mut engine = Engine::open_draft(["a"]);
        let err = engine
            .execute("develop.set", &set_params("__no_such_module__", &json!({})))
            .expect_err("unknown module fails");
        assert!(matches!(err, CommandError::BadParam { .. }), "{err}");
        assert_eq!(engine.photo_len("a"), Some(1));
    }

    #[test]
    fn set_accepts_a_registry_id_resolved_at_runtime() {
        let first = lightamer_registry::all_descs()
            .into_iter()
            .next()
            .map(|desc| desc.id.to_owned())
            .expect("registry non-empty");
        let mut engine = Engine::open_draft(["a"]);
        engine
            .execute("develop.set", &set_params(&first, &json!({})))
            .expect("registry id runs");
        assert_eq!(engine.photo_len("a"), Some(2));
    }

    #[test]
    fn set_validates_declared_fields_and_passes_undeclared_through() {
        static FIELDS: &[ParamField] = &[ParamField {
            name: "p_num",
            ty: ParamType::Float,
        }];
        let mut engine = Engine::open_draft(["a"]);
        engine.set_param_lookup(|_| {
            Some(ParamsDesc {
                fields: Some(FIELDS),
            })
        });
        let err = engine
            .execute(
                "develop.set",
                &set_params("mod_a", &json!({"p_num": {"type": "bool", "value": true}})),
            )
            .expect_err("wrong kind fails");
        assert!(matches!(err, CommandError::BadParam { .. }), "{err}");
        // Declared and correct, plus an undeclared name: both land.
        engine
            .execute(
                "develop.set",
                &set_params(
                    "mod_a",
                    &json!({"p_num": {"type": "float", "value": 2.0}, "p_free": {"type": "text", "value": "kept"}}),
                ),
            )
            .expect("mixed patch runs");
        let settings = engine.photo_settings("a").expect("snapshot");
        let instance = settings.instances.get("mod_a", 0).expect("instance");
        assert_eq!(instance.params.len(), 2);
    }

    #[test]
    fn set_rejects_an_untagged_patch_value() {
        let mut engine = open_draft();
        let err = engine
            .execute("develop.set", &set_params("mod_a", &json!({"p_num": 1.5})))
            .expect_err("raw number fails");
        assert!(matches!(err, CommandError::BadParam { .. }), "{err}");
    }

    #[test]
    fn reset_returns_photos_to_defaults() {
        let mut engine = open_draft();
        engine
            .execute(
                "develop.set",
                &set_params("mod_a", &json!({"p": {"type": "bool", "value": true}})),
            )
            .expect("set");
        let out = engine
            .execute("develop.reset", &json!({"ids": ["a", "b"]}))
            .expect("reset runs");
        assert_eq!(out, json!({"reset": 2}));
        for (id, steps) in [("a", 3), ("b", 2)] {
            assert_eq!(engine.photo_len(id), Some(steps));
            assert_eq!(
                engine.photo_labels(id).expect("labels").last(),
                Some(&"develop.reset".to_owned())
            );
            let settings = engine.photo_settings(id).expect("snapshot");
            assert_eq!(settings.instances.len(), 0);
            assert_eq!(settings.process, lightamer_history::ProcessVersion::LATEST);
        }
    }

    #[test]
    fn copy_paste_replaces_instances_and_keeps_the_target_process() {
        let mut engine = open_draft();
        engine
            .execute(
                "develop.set",
                &set_params("mod_a", &json!({"p": {"type": "bool", "value": true}})),
            )
            .expect("set");
        let out = engine
            .execute("develop.copy", &json!({"id": "a"}))
            .expect("copy runs");
        assert_eq!(out, json!({"modules": 1}));
        assert!(engine.has_clipboard());
        let before_process = engine.photo_settings("b").expect("snapshot").process;
        engine
            .execute("develop.paste", &json!({"ids": ["b"]}))
            .expect("paste runs");
        assert_eq!(engine.photo_len("b"), Some(2));
        assert_eq!(
            engine.photo_labels("b").expect("labels").last(),
            Some(&"develop.paste".to_owned())
        );
        let target = engine.photo_settings("b").expect("snapshot");
        assert_eq!(target.process, before_process);
        assert_eq!(target.instances.len(), 1);
        assert!(target.instances.get("mod_a", 0).is_some());
    }

    #[test]
    fn paste_with_an_empty_clipboard_is_an_error() {
        let mut engine = open_draft();
        let err = engine
            .execute("develop.paste", &json!({"ids": ["a"]}))
            .expect_err("empty clipboard fails");
        assert!(matches!(err, CommandError::EmptyClipboard { .. }), "{err}");
        assert_eq!(engine.photo_len("a"), Some(1));
    }

    #[test]
    fn interaction_folds_many_updates_into_one_step() {
        let mut engine = open_draft();
        engine
            .execute("develop.beginInteraction", &json!({"id": "a"}))
            .expect("begin");
        for value in [1.0, 2.0, 3.0] {
            engine
                .execute(
                    "develop.updateInteraction",
                    &json!({"id": "a", "module": "mod_a", "patch": {"p": {"type": "float", "value": value}}}),
                )
                .expect("update runs");
            assert_eq!(engine.photo_len("a"), Some(1), "no step mid-drag");
        }
        let live = engine.photo_settings("a").expect("live snapshot");
        assert_eq!(
            live.instances
                .get("mod_a", 0)
                .expect("instance")
                .params
                .get("p"),
            Some(&SettingValue::Float(3.0))
        );
        engine
            .execute("develop.endInteraction", &json!({"id": "a"}))
            .expect("end");
        assert_eq!(engine.photo_len("a"), Some(2));
        assert_eq!(
            engine.photo_labels("a").expect("labels").last(),
            Some(&"develop.endInteraction".to_owned())
        );
    }

    #[test]
    fn interaction_cancel_restores_the_pre_drag_settings() {
        let mut engine = open_draft();
        engine
            .execute(
                "develop.set",
                &set_params("mod_a", &json!({"p": {"type": "float", "value": 1.0}})),
            )
            .expect("set");
        let before = engine.photo_settings("a").expect("snapshot");
        engine
            .execute("develop.beginInteraction", &json!({"id": "a"}))
            .expect("begin");
        engine
            .execute(
                "develop.updateInteraction",
                &json!({"id": "a", "module": "mod_a", "patch": {"p": {"type": "float", "value": 9.0}}}),
            )
            .expect("update");
        engine
            .execute("develop.cancelInteraction", &json!({"id": "a"}))
            .expect("cancel");
        assert_eq!(engine.photo_settings("a").expect("snapshot"), before);
        assert_eq!(engine.photo_len("a"), Some(2));
    }

    #[test]
    fn update_without_a_begin_reports_no_interaction() {
        let mut engine = open_draft();
        let err = engine
            .execute(
                "develop.updateInteraction",
                &json!({"id": "a", "module": "mod_a", "patch": {}}),
            )
            .expect_err("update without begin fails");
        assert!(matches!(err, CommandError::NoInteraction { .. }), "{err}");
    }

    #[test]
    fn end_and_cancel_without_a_begin_succeed_quietly() {
        let mut engine = open_draft();
        for cmd in ["develop.endInteraction", "develop.cancelInteraction"] {
            let out = engine
                .execute(cmd, &json!({"id": "a"}))
                .expect("quiet success");
            assert_eq!(out, Value::Null);
        }
        assert_eq!(engine.photo_len("a"), Some(1));
    }

    fn open_blend_draft() -> Engine {
        let mut engine = Engine::open_draft(["a"]);
        engine.set_param_lookup(|_| Some(ParamsDesc::unset()));
        engine.set_flag_lookup(|_| Some(ModuleFlags::BLEND));
        engine
    }

    fn set_blend(module: &str, blend: Value) -> Value {
        let mut params = serde_json::Map::new();
        params.insert("ids".to_owned(), json!(["a"]));
        params.insert("module".to_owned(), json!(module));
        params.insert("patch".to_owned(), json!({}));
        params.insert("blend".to_owned(), blend);
        Value::Object(params)
    }

    #[test]
    fn set_stores_keeps_and_clears_blend() {
        let mut engine = open_blend_draft();
        engine
            .execute("develop.set", &set_blend("mod_a", json!({"opacity": 50.0})))
            .expect("set runs");
        let get = |engine: &Engine| {
            engine
                .photo_settings("a")
                .expect("snapshot")
                .instances
                .get("mod_a", 0)
                .expect("instance")
                .blend
                .clone()
                .map(|settings| settings.opacity.to_bits())
        };
        assert_eq!(get(&engine), Some(50.0f32.to_bits()));
        // Absent keeps: a second set without the key leaves the opacity.
        engine
            .execute("develop.set", &set_params("mod_a", &json!({})))
            .expect("keep runs");
        assert_eq!(get(&engine), Some(50.0f32.to_bits()));
        // Explicit null clears back to no blending.
        engine
            .execute("develop.set", &set_blend("mod_a", Value::Null))
            .expect("clear runs");
        assert!(
            engine
                .photo_settings("a")
                .expect("snapshot")
                .instances
                .get("mod_a", 0)
                .expect("instance")
                .blend
                .is_none()
        );
        assert_eq!(engine.photo_len("a"), Some(4));
    }

    fn set_mask(module: &str, mask: Value) -> Value {
        let mut params = serde_json::Map::new();
        params.insert("ids".to_owned(), json!(["a"]));
        params.insert("module".to_owned(), json!(module));
        params.insert("patch".to_owned(), json!({}));
        params.insert("mask".to_owned(), mask);
        Value::Object(params)
    }

    fn circle_mask_json(radius: f64) -> Value {
        json!({"shapes": [{
            "kind": "circle",
            "center": [0.5, 0.5],
            "radius": radius,
            "border": 0.05,
        }]})
    }

    fn ellipse_mask_json() -> Value {
        json!({"shapes": [{
            "kind": "ellipse",
            "center": [0.5, 0.5],
            "radius": [0.30, 0.18],
            "rotation": 30.0,
            "border": 0.05,
            "proportional": false,
        }]})
    }

    fn stored_blend(engine: &Engine) -> Option<lightamer_blend::BlendSettings> {
        engine
            .photo_settings("a")
            .expect("snapshot")
            .instances
            .get("mod_a", 0)
            .expect("instance")
            .blend
            .clone()
    }

    #[test]
    fn set_stores_and_clears_the_drawn_mask() {
        let mut engine = open_blend_draft();
        // A mask without a blend creates one at full opacity.
        engine
            .execute("develop.set", &set_mask("mod_a", circle_mask_json(0.25)))
            .expect("set mask runs");
        let stored = stored_blend(&engine).expect("blend implied");
        assert_eq!(stored.opacity.to_bits(), 100.0f32.to_bits());
        let mask = stored.mask.expect("mask stored");
        assert_eq!(mask.shapes.len(), 1);
        assert_eq!(
            mask,
            lightamer_blend::MaskSpec::new(vec![lightamer_blend::MaskShapeSettings {
                shape: lightamer_blend::mask::Shape::Circle(lightamer_blend::mask::CircleShape {
                    center: [0.5, 0.5],
                    radius: 0.25,
                    border: 0.05,
                }),
                opacity: 1.0,
                invert: false,
            }])
        );
        // An opacity-only patch keeps the stored mask.
        engine
            .execute("develop.set", &set_blend("mod_a", json!({"opacity": 30.0})))
            .expect("opacity patch runs");
        let stored = stored_blend(&engine).expect("still blended");
        assert_eq!(stored.opacity.to_bits(), 30.0f32.to_bits());
        assert!(stored.mask.is_some(), "opacity-only patch dropped the mask");
        // An explicit null clears the mask but keeps the blend.
        engine
            .execute("develop.set", &set_mask("mod_a", Value::Null))
            .expect("clear runs");
        let stored = stored_blend(&engine).expect("blend survives the clear");
        assert!(stored.mask.is_none());
        assert_eq!(stored.opacity.to_bits(), 30.0f32.to_bits());
    }

    #[test]
    fn set_stores_and_clears_an_ellipse_mask() {
        use lightamer_blend::mask::{EllipseShape, MaskShapeSettings, Shape};
        let mut engine = open_blend_draft();
        engine
            .execute("develop.set", &set_mask("mod_a", ellipse_mask_json()))
            .expect("set ellipse mask runs");
        let stored = stored_blend(&engine).expect("blend implied");
        assert_eq!(
            stored.mask,
            Some(lightamer_blend::MaskSpec::new(vec![MaskShapeSettings {
                shape: Shape::Ellipse(EllipseShape {
                    center: [0.5, 0.5],
                    radius: [0.30, 0.18],
                    rotation: 30.0,
                    border: 0.05,
                    proportional: false,
                }),
                opacity: 1.0,
                invert: false,
            }]))
        );
        // The `proportional` flag rides the wire (serde default is false).
        engine
            .execute(
                "develop.set",
                &set_mask(
                    "mod_a",
                    json!({"shapes": [{
                        "kind": "ellipse",
                        "center": [0.5, 0.5],
                        "radius": [0.18, 0.30],
                        "rotation": -20.0,
                        "border": 0.05,
                        "proportional": true,
                    }]}),
                ),
            )
            .expect("set proportional ellipse runs");
        let stored = stored_blend(&engine).expect("still blended");
        assert_eq!(
            stored.mask,
            Some(lightamer_blend::MaskSpec::new(vec![MaskShapeSettings {
                shape: Shape::Ellipse(EllipseShape {
                    center: [0.5, 0.5],
                    radius: [0.18, 0.30],
                    rotation: -20.0,
                    border: 0.05,
                    proportional: true,
                }),
                opacity: 1.0,
                invert: false,
            }])),
            "proportional and both radii ride the wire"
        );
        engine
            .execute("develop.set", &set_mask("mod_a", Value::Null))
            .expect("clear runs");
        assert!(
            stored_blend(&engine)
                .expect("blend survives")
                .mask
                .is_none()
        );
    }

    #[test]
    fn set_refuses_mask_without_the_flag() {
        let mut engine = Engine::open_draft(["a"]);
        engine.set_param_lookup(|_| Some(ParamsDesc::unset()));
        engine.set_flag_lookup(|_| None);
        let err = engine
            .execute("develop.set", &set_mask("mod_a", circle_mask_json(0.2)))
            .expect_err("flagless mask fails");
        assert!(matches!(err, CommandError::BadParam { .. }), "{err}");
        assert_eq!(engine.photo_len("a"), Some(1), "snapshot unchanged");
    }

    fn parametric_mask_json(blendif: u32) -> Value {
        let mut parameters = vec![0.0f64; 64];
        parameters[0..4].copy_from_slice(&[0.2, 0.4, 0.6, 0.8]);
        json!({"shapes": [{
            "kind": "parametric",
            "blendif": blendif,
            "parameters": parameters,
            "boost": vec![0.0f64; 16],
            "colorspace": "lab",
            "channel": 0,
            "in_out": 0,
            "disabled": 0,
        }]})
    }

    #[test]
    fn parse_mask_takes_parametric_and_names_the_refusal() {
        let mut params = serde_json::Map::new();
        params.insert("mask".to_owned(), parametric_mask_json(1));
        assert!(matches!(
            super::parse_mask("develop.set", &params),
            Ok(super::MaskPatch::Set(_))
        ));
        params.insert("mask".to_owned(), parametric_mask_json(1 << 8));
        let err = super::parse_mask("develop.set", &params).expect_err("C channel refused");
        assert!(
            matches!(&err, CommandError::BadParam { reason, .. } if reason.as_str() == "mask is not renderable"),
            "{err}"
        );
        params.insert("mask".to_owned(), json!(7.0));
        let err = super::parse_mask("develop.set", &params).expect_err("number is not a spec");
        assert!(
            matches!(&err, CommandError::BadParam { reason, .. } if reason.starts_with("not a mask spec")),
            "{err}"
        );
    }

    #[test]
    fn set_refuses_malformed_mask() {
        let mut engine = open_blend_draft();
        for bad in [
            json!({"shapes": []}),
            json!({"shapes": [{"kind": "circle", "center": [0.5, 0.5], "radius": -0.2, "border": 0.0}]}),
            json!({"shapes": [{"kind": "circle"}]}),
            json!({"shapes": [{"kind": "triangle", "radius": 0.2}]}),
            json!([0.5, 0.5]),
            json!(7.0),
        ] {
            let err = engine
                .execute("develop.set", &set_mask("mod_a", bad))
                .expect_err("malformed mask fails");
            assert!(matches!(err, CommandError::BadParam { .. }), "{err}");
        }
        assert_eq!(engine.photo_len("a"), Some(1), "snapshot unchanged");
        // A cleared blend cannot carry a mask in the same command.
        let mut params = serde_json::Map::new();
        params.insert("ids".to_owned(), json!(["a"]));
        params.insert("module".to_owned(), json!("mod_a"));
        params.insert("patch".to_owned(), json!({}));
        params.insert("blend".to_owned(), Value::Null);
        params.insert("mask".to_owned(), circle_mask_json(0.2));
        let err = engine
            .execute("develop.set", &Value::Object(params))
            .expect_err("clear+mask is contradictory");
        assert!(matches!(err, CommandError::BadParam { .. }), "{err}");
        assert_eq!(engine.photo_len("a"), Some(1), "snapshot unchanged");
    }

    #[test]
    fn set_refuses_blend_without_the_flag() {
        let mut engine = Engine::open_draft(["a"]);
        engine.set_param_lookup(|_| Some(ParamsDesc::unset()));
        engine.set_flag_lookup(|_| None);
        for blend in [
            json!({"opacity": 50.0}),
            json!({"opacity": 50.0, "mode": "multiply"}),
        ] {
            let err = engine
                .execute("develop.set", &set_blend("mod_a", blend))
                .expect_err("flagless blend fails");
            assert!(matches!(err, CommandError::BadParam { .. }), "{err}");
        }
        assert_eq!(engine.photo_len("a"), Some(1), "snapshot unchanged");
    }

    #[test]
    fn set_refuses_malformed_blend() {
        let mut engine = open_blend_draft();
        for bad in [
            json!({"opacity": 101.0}),
            json!({"opacity": -0.5}),
            json!({"opacity": "half"}),
            json!({"opacity": 50.0, "extra": 1}),
            json!({"opacity": 50.0, "mode": Value::Null}),
            json!({"opacity": 50.0, "mode": 3}),
            json!({"opacity": 50.0, "mode": "Screen"}),
            json!({"opacity": 50.0, "mode": "soft_light"}),
            json!({"opacity": 50.0, "mode": ""}),
            json!({}),
            json!([50.0]),
            json!(50.0),
        ] {
            let err = engine
                .execute("develop.set", &set_blend("mod_a", bad))
                .expect_err("malformed blend fails");
            assert!(matches!(err, CommandError::BadParam { .. }), "{err}");
        }
        assert_eq!(engine.photo_len("a"), Some(1), "snapshot unchanged");
    }

    /// Pins the blend wire the command accepted before any mode key existed
    /// (B14-2b): the same table must stay green once `mode` lands.
    #[test]
    fn parse_blend_pins_the_opacity_only_wire() {
        fn params(raw: Value) -> serde_json::Map<String, Value> {
            let mut map = serde_json::Map::new();
            map.insert("blend".to_owned(), raw);
            map
        }
        fn stored(patch: super::BlendPatch) -> Option<lightamer_blend::BlendSettings> {
            match patch {
                super::BlendPatch::Set { settings, .. } => Some(settings),
                super::BlendPatch::Keep | super::BlendPatch::Clear => None,
            }
        }
        assert!(matches!(
            super::parse_blend("develop.set", &serde_json::Map::new()),
            Ok(super::BlendPatch::Keep)
        ));
        assert!(matches!(
            super::parse_blend("develop.set", &params(Value::Null)),
            Ok(super::BlendPatch::Clear)
        ));
        let settings = stored(
            super::parse_blend("develop.set", &params(json!({"opacity": 50})))
                .expect("opacity-only object"),
        )
        .expect("a stored blend");
        assert_eq!(settings.opacity.to_bits(), 50.0f32.to_bits());
        assert_eq!(settings.mode, lightamer_blend::BlendMode::Normal2);
        assert!(settings.mask.is_none());
        for bad in [
            json!([50.0]),
            json!(50.0),
            json!("50"),
            json!({}),
            json!({"opacity": "half"}),
            json!({"opacity": 101.0}),
            json!({"opacity": -0.5}),
            json!({"opacity": 50.0, "extra": 1}),
        ] {
            let err = super::parse_blend("develop.set", &params(bad.clone()))
                .expect_err("malformed blend refused");
            assert!(
                matches!(&err, CommandError::BadParam { key, .. } if key == "blend"),
                "{bad}: {err}"
            );
        }
    }

    /// The same pin at command level: a patch naming no mode stores the full
    /// settings a mode-less instance produced before the mode key existed.
    #[test]
    fn opacity_only_patch_stores_the_pre_mode_settings() {
        let mut engine = open_blend_draft();
        engine
            .execute("develop.set", &set_blend("mod_a", json!({"opacity": 30.0})))
            .expect("set 30");
        engine
            .execute("develop.set", &set_blend("mod_a", json!({"opacity": 50.0})))
            .expect("set 50");
        assert_eq!(
            stored_blend(&engine),
            Some(lightamer_blend::BlendSettings {
                opacity: 50.0,
                mode: lightamer_blend::BlendMode::Normal2,
                mask: None,
            })
        );
    }

    fn blend_mode_name(mode: lightamer_blend::BlendMode) -> String {
        serde_json::to_value(mode)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .expect("serde renames every mode to a string")
    }

    #[test]
    fn set_stores_every_blend_mode_name() {
        use lightamer_blend::BlendMode;
        let mut engine = open_blend_draft();
        for mode in BlendMode::ALL {
            let name = blend_mode_name(mode);
            engine
                .execute(
                    "develop.set",
                    &set_blend("mod_a", json!({"opacity": 40.0, "mode": name})),
                )
                .expect("every wire name is accepted");
            assert_eq!(stored_blend(&engine).expect("stored").mode, mode, "{name}");
        }
        assert_eq!(engine.photo_len("a"), Some(13), "one step per set");
    }

    #[test]
    fn opacity_only_patches_keep_the_mode_and_normal2_resets_it() {
        use lightamer_blend::BlendMode;
        let mut engine = open_blend_draft();
        // A fresh instance without a mode key blends normal.
        engine
            .execute("develop.set", &set_blend("mod_a", json!({"opacity": 50.0})))
            .expect("plain set");
        assert_eq!(
            stored_blend(&engine).expect("stored").mode,
            BlendMode::Normal2
        );
        // Multiply survives a later opacity-only patch.
        engine
            .execute(
                "develop.set",
                &set_blend("mod_a", json!({"opacity": 60.0, "mode": "multiply"})),
            )
            .expect("mode set");
        engine
            .execute("develop.set", &set_blend("mod_a", json!({"opacity": 70.0})))
            .expect("keep set");
        let stored = stored_blend(&engine).expect("stored");
        assert_eq!(stored.mode, BlendMode::Multiply);
        assert_eq!(stored.opacity.to_bits(), 70.0f32.to_bits());
        // An explicit "normal2" resets, another name switches.
        engine
            .execute(
                "develop.set",
                &set_blend("mod_a", json!({"opacity": 70.0, "mode": "normal2"})),
            )
            .expect("reset set");
        assert_eq!(
            stored_blend(&engine).expect("stored").mode,
            BlendMode::Normal2
        );
        engine
            .execute(
                "develop.set",
                &set_blend("mod_a", json!({"opacity": 70.0, "mode": "screen"})),
            )
            .expect("switch set");
        assert_eq!(
            stored_blend(&engine).expect("stored").mode,
            BlendMode::Screen
        );
        // A patch with no blend key at all keeps the mode too.
        engine
            .execute("develop.set", &set_params("mod_a", &json!({})))
            .expect("bare patch");
        assert_eq!(
            stored_blend(&engine).expect("stored").mode,
            BlendMode::Screen
        );
    }

    #[test]
    fn clearing_the_blend_drops_the_mode() {
        use lightamer_blend::BlendMode;
        let mut engine = open_blend_draft();
        engine
            .execute(
                "develop.set",
                &set_blend("mod_a", json!({"opacity": 50.0, "mode": "screen"})),
            )
            .expect("set");
        engine
            .execute("develop.set", &set_blend("mod_a", Value::Null))
            .expect("clear");
        assert!(stored_blend(&engine).is_none());
        // A later set starts from the default mode again.
        engine
            .execute("develop.set", &set_blend("mod_a", json!({"opacity": 10.0})))
            .expect("fresh set");
        assert_eq!(
            stored_blend(&engine).expect("stored").mode,
            BlendMode::Normal2
        );
    }

    #[test]
    fn mask_null_keeps_a_non_default_mode() {
        use lightamer_blend::BlendMode;
        let mut engine = open_blend_draft();
        engine
            .execute(
                "develop.set",
                &set_blend("mod_a", json!({"opacity": 50.0, "mode": "softlight"})),
            )
            .expect("mode set");
        engine
            .execute("develop.set", &set_mask("mod_a", circle_mask_json(0.25)))
            .expect("mask set");
        let stored = stored_blend(&engine).expect("stored");
        assert!(stored.mask.is_some());
        assert_eq!(
            stored.mode,
            BlendMode::SoftLight,
            "mask patch kept the mode"
        );
        // An opacity-only patch on the masked instance keeps both the mask
        // and the non-default mode.
        engine
            .execute("develop.set", &set_blend("mod_a", json!({"opacity": 35.0})))
            .expect("opacity-only patch");
        let stored = stored_blend(&engine).expect("stored");
        assert_eq!(stored.opacity.to_bits(), 35.0f32.to_bits());
        assert!(stored.mask.is_some(), "opacity-only patch dropped the mask");
        assert_eq!(
            stored.mode,
            BlendMode::SoftLight,
            "opacity-only patch dropped the mode"
        );
        engine
            .execute("develop.set", &set_mask("mod_a", Value::Null))
            .expect("mask clear");
        let stored = stored_blend(&engine).expect("blend survives");
        assert!(stored.mask.is_none());
        assert_eq!(
            stored.mode,
            BlendMode::SoftLight,
            "mask clear kept the mode"
        );
        assert_eq!(stored.opacity.to_bits(), 35.0f32.to_bits());
    }

    #[test]
    fn set_names_the_legal_modes_on_an_unknown_name() {
        let mut engine = open_blend_draft();
        let err = engine
            .execute(
                "develop.set",
                &set_blend("mod_a", json!({"opacity": 50.0, "mode": "soft_light"})),
            )
            .expect_err("soft_light is not a wire name");
        let (key, reason) = match &err {
            CommandError::BadParam { key, reason, .. } => (key.clone(), reason.clone()),
            other => (String::new(), format!("{other}")),
        };
        assert_eq!(key, "blend");
        assert!(reason.contains("softlight"), "{reason}");
        assert!(reason.contains("normal2"), "{reason}");
    }

    #[test]
    fn non_default_modes_write_the_mode_key_in_the_canonical_json() {
        let mut engine = open_blend_draft();
        engine
            .execute("develop.set", &set_blend("mod_a", json!({"opacity": 50.0})))
            .expect("set");
        let settings = engine.photo_settings("a").expect("snapshot");
        let text = settings.canonical_json().expect("canonical");
        assert!(!text.contains("\"mode\""), "{text}");
        assert_eq!(
            lightamer_history::PhotoSettings::from_json(&text).expect("round trip"),
            *settings
        );
        engine
            .execute(
                "develop.set",
                &set_blend("mod_a", json!({"opacity": 50.0, "mode": "multiply"})),
            )
            .expect("mode set");
        let settings = engine.photo_settings("a").expect("snapshot");
        let text = settings.canonical_json().expect("canonical");
        assert!(text.contains("\"mode\":\"multiply\""), "{text}");
        assert_eq!(
            lightamer_history::PhotoSettings::from_json(&text).expect("round trip"),
            *settings
        );
    }

    #[test]
    fn update_interaction_keeps_and_changes_the_mode() {
        use lightamer_blend::BlendMode;
        let mut engine = open_blend_draft();
        engine
            .execute(
                "develop.set",
                &set_blend("mod_a", json!({"opacity": 50.0, "mode": "multiply"})),
            )
            .expect("set");
        engine
            .execute("develop.beginInteraction", &json!({"id": "a"}))
            .expect("begin");
        engine
            .execute(
                "develop.updateInteraction",
                &json!({"id": "a", "module": "mod_a", "patch": {}, "blend": {"opacity": 60.0}}),
            )
            .expect("keep update");
        assert_eq!(
            stored_blend(&engine).expect("live").mode,
            BlendMode::Multiply
        );
        engine
            .execute(
                "develop.updateInteraction",
                &json!({"id": "a", "module": "mod_a", "patch": {},
                        "blend": {"opacity": 60.0, "mode": "difference2"}}),
            )
            .expect("change update");
        assert_eq!(
            stored_blend(&engine).expect("live").mode,
            BlendMode::Difference2
        );
        engine
            .execute("develop.endInteraction", &json!({"id": "a"}))
            .expect("end");
        assert_eq!(
            stored_blend(&engine).expect("committed").mode,
            BlendMode::Difference2
        );
        assert_eq!(
            engine.photo_len("a"),
            Some(3),
            "set plus one step on commit"
        );
    }

    #[test]
    fn update_carries_blend_live_without_a_step() {
        let mut engine = open_blend_draft();
        engine
            .execute("develop.beginInteraction", &json!({"id": "a"}))
            .expect("begin");
        engine
            .execute(
                "develop.updateInteraction",
                &json!({"id": "a", "module": "mod_a", "patch": {}, "blend": {"opacity": 75.0}}),
            )
            .expect("update runs");
        assert_eq!(engine.photo_len("a"), Some(1), "no step mid-drag");
        let live = engine.photo_settings("a").expect("live snapshot");
        assert_eq!(
            live.instances
                .get("mod_a", 0)
                .expect("instance")
                .blend
                .as_ref()
                .map(|settings| settings.opacity.to_bits()),
            Some(75.0f32.to_bits())
        );
        engine
            .execute("develop.endInteraction", &json!({"id": "a"}))
            .expect("end");
        assert_eq!(engine.photo_len("a"), Some(2), "one step on commit");
    }

    fn open_trio() -> Engine {
        let mut engine = Engine::open_draft(["a", "b", "c"]);
        engine.set_param_lookup(|_| Some(ParamsDesc::unset()));
        engine
    }

    fn set_ids_params(ids: &[&str], module: &str, patch: &Value) -> Value {
        json!({"ids": ids, "module": module, "patch": patch})
    }

    fn float_of(engine: &Engine, photo: &str, module: &str, param: &str) -> Option<f64> {
        let settings = engine.photo_settings(photo)?;
        let instance = settings.instances.get(module, 0)?;
        match instance.params.get(param)? {
            SettingValue::Float(value) => Some(*value),
            _ => None,
        }
    }

    #[test]
    fn sync_without_selection_merges_all_source_modules() {
        let mut engine = open_draft();
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["a"],
                    "mod_a",
                    &json!({"p": {"type": "float", "value": 1.0}}),
                ),
            )
            .expect("set a mod_a");
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["a"],
                    "mod_b",
                    &json!({"q": {"type": "float", "value": 2.0}}),
                ),
            )
            .expect("set a mod_b");
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["b"],
                    "mod_a",
                    &json!({"p": {"type": "float", "value": 9.0}}),
                ),
            )
            .expect("set b mod_a");
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["b"],
                    "mod_c",
                    &json!({"r": {"type": "float", "value": 3.0}}),
                ),
            )
            .expect("set b mod_c");
        let source_before = engine.photo_settings("a").expect("snapshot");
        let out = engine
            .execute("develop.sync", &json!({"id": "a", "ids": ["b"]}))
            .expect("sync runs");
        assert_eq!(out, json!({"synced": 1}));
        assert_eq!(engine.photo_len("b"), Some(4));
        assert_eq!(
            engine.photo_labels("b").expect("labels").last(),
            Some(&"develop.sync".to_owned())
        );
        assert_eq!(float_of(&engine, "b", "mod_a", "p"), Some(1.0));
        assert_eq!(float_of(&engine, "b", "mod_b", "q"), Some(2.0));
        assert_eq!(float_of(&engine, "b", "mod_c", "r"), Some(3.0));
        assert_eq!(engine.photo_len("a"), Some(3));
        assert_eq!(engine.photo_settings("a").expect("snapshot"), source_before);
    }

    #[test]
    fn sync_module_grain_replaces_adds_and_leaves_the_rest() {
        let mut engine = open_draft();
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["a"],
                    "mod_a",
                    &json!({"p": {"type": "float", "value": 1.0}}),
                ),
            )
            .expect("set a mod_a");
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["a"],
                    "mod_b",
                    &json!({"q": {"type": "float", "value": 2.0}}),
                ),
            )
            .expect("set a mod_b");
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["b"],
                    "mod_a",
                    &json!({"p": {"type": "float", "value": 9.0}}),
                ),
            )
            .expect("set b mod_a");
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["b"],
                    "mod_c",
                    &json!({"r": {"type": "float", "value": 3.0}}),
                ),
            )
            .expect("set b mod_c");
        engine
            .execute(
                "develop.sync",
                &json!({"id": "a", "ids": ["b"], "selection": ["mod_a", "mod_b"]}),
            )
            .expect("sync runs");
        assert_eq!(float_of(&engine, "b", "mod_a", "p"), Some(1.0));
        assert_eq!(float_of(&engine, "b", "mod_b", "q"), Some(2.0));
        assert_eq!(float_of(&engine, "b", "mod_c", "r"), Some(3.0));
    }

    #[test]
    fn sync_param_grain_overwrites_only_named_params() {
        let mut engine = open_draft();
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["a"],
                    "mod_a",
                    &json!({"p": {"type": "float", "value": 1.0}, "q": {"type": "float", "value": 1.0}}),
                ),
            )
            .expect("set a");
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["b"],
                    "mod_a",
                    &json!({"p": {"type": "float", "value": 9.0}, "q": {"type": "float", "value": 9.0}}),
                ),
            )
            .expect("set b");
        engine
            .execute(
                "develop.sync",
                &json!({"id": "a", "ids": ["b"], "selection": ["mod_a.p"]}),
            )
            .expect("sync runs");
        assert_eq!(float_of(&engine, "b", "mod_a", "p"), Some(1.0));
        assert_eq!(float_of(&engine, "b", "mod_a", "q"), Some(9.0));
    }

    #[test]
    fn sync_param_grain_creates_a_missing_instance_with_only_named_params() {
        let mut engine = open_draft();
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["a"],
                    "mod_a",
                    &json!({"p": {"type": "float", "value": 1.0}, "q": {"type": "float", "value": 1.0}}),
                ),
            )
            .expect("set a");
        engine
            .execute(
                "develop.sync",
                &json!({"id": "a", "ids": ["b"], "selection": ["mod_a.p"]}),
            )
            .expect("sync runs");
        let settings = engine.photo_settings("b").expect("snapshot");
        let instance = settings.instances.get("mod_a", 0).expect("instance");
        assert_eq!(instance.params.len(), 1);
        assert_eq!(instance.params.get("p"), Some(&SettingValue::Float(1.0)));
    }

    #[test]
    fn sync_keeps_the_target_process_and_labels_each_step() {
        let mut engine = open_trio();
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["a"],
                    "mod_a",
                    &json!({"p": {"type": "float", "value": 1.0}}),
                ),
            )
            .expect("set a");
        for photo in ["b", "c"] {
            let mut settings = (*engine.photo_settings(photo).expect("snapshot")).clone();
            settings.process = lightamer_history::ProcessVersion(0);
            engine
                .stack_mut(photo)
                .expect("stack")
                .commit("test", std::sync::Arc::new(settings));
        }
        let out = engine
            .execute("develop.sync", &json!({"id": "a", "ids": ["b", "c"]}))
            .expect("sync runs");
        assert_eq!(out, json!({"synced": 2}));
        for photo in ["b", "c"] {
            let settings = engine.photo_settings(photo).expect("snapshot");
            assert_eq!(settings.process, lightamer_history::ProcessVersion(0));
            assert_eq!(
                engine.photo_labels(photo).expect("labels").last(),
                Some(&"develop.sync".to_owned())
            );
            assert!(settings.instances.get("mod_a", 0).is_some());
        }
        assert_eq!(engine.photo_len("a"), Some(2));
    }

    #[test]
    fn sync_with_an_unknown_source_changes_nothing() {
        let mut engine = open_draft();
        let before = engine.state_digest();
        let err = engine
            .execute("develop.sync", &json!({"id": "ghost", "ids": ["b"]}))
            .expect_err("unknown source fails");
        assert!(matches!(err, CommandError::NoPhoto { .. }), "{err}");
        assert_eq!(engine.state_digest(), before);
        assert_eq!(engine.photo_len("b"), Some(1));
    }

    #[test]
    fn sync_rejects_an_unknown_module_in_the_selection() {
        let mut engine = Engine::open_draft(["a", "b"]);
        let before = engine.state_digest();
        let err = engine
            .execute(
                "develop.sync",
                &json!({"id": "a", "ids": ["b"], "selection": ["__no_such_module__"]}),
            )
            .expect_err("unknown module fails");
        assert!(matches!(err, CommandError::BadParam { .. }), "{err}");
        assert_eq!(engine.state_digest(), before);
    }

    #[test]
    fn sync_rejects_an_unknown_param_in_the_selection() {
        static FIELDS: &[ParamField] = &[ParamField {
            name: "p_ok",
            ty: ParamType::Float,
        }];
        let mut engine = Engine::open_draft(["a", "b"]);
        engine.set_param_lookup(|_| {
            Some(ParamsDesc {
                fields: Some(FIELDS),
            })
        });
        let before = engine.state_digest();
        let err = engine
            .execute(
                "develop.sync",
                &json!({"id": "a", "ids": ["b"], "selection": ["mod_a.p_nope"]}),
            )
            .expect_err("unknown param fails");
        assert!(matches!(err, CommandError::BadParam { .. }), "{err}");
        assert_eq!(engine.state_digest(), before);
    }

    #[test]
    fn sync_rejects_mixed_and_malformed_selections() {
        let bad = [
            json!(["mod_a", "mod_b.p"]),
            json!([]),
            json!([""]),
            json!(["mod_a."]),
            json!([".p"]),
            json!(["mod_a.p.q"]),
            json!("mod_a"),
            json!([42]),
        ];
        for selection in bad {
            let mut engine = open_draft();
            let before = engine.state_digest();
            let err = engine
                .execute(
                    "develop.sync",
                    &json!({"id": "a", "ids": ["b"], "selection": selection}),
                )
                .expect_err("bad selection fails");
            assert!(matches!(err, CommandError::BadParam { .. }), "{err}");
            assert_eq!(engine.state_digest(), before);
        }
    }

    #[test]
    fn merge_without_selection_merges_all_clipboard_modules() {
        let mut engine = open_draft();
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["a"],
                    "mod_a",
                    &json!({"p": {"type": "float", "value": 1.0}}),
                ),
            )
            .expect("set a mod_a");
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["a"],
                    "mod_b",
                    &json!({"q": {"type": "float", "value": 2.0}}),
                ),
            )
            .expect("set a mod_b");
        engine
            .execute("develop.copy", &json!({"id": "a"}))
            .expect("copy");
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["b"],
                    "mod_c",
                    &json!({"r": {"type": "float", "value": 3.0}}),
                ),
            )
            .expect("set b mod_c");
        let out = engine
            .execute("develop.merge", &json!({"ids": ["b"]}))
            .expect("merge runs");
        assert_eq!(out, json!({"merged": 1}));
        assert_eq!(
            engine.photo_labels("b").expect("labels").last(),
            Some(&"develop.merge".to_owned())
        );
        assert_eq!(float_of(&engine, "b", "mod_a", "p"), Some(1.0));
        assert_eq!(float_of(&engine, "b", "mod_b", "q"), Some(2.0));
        assert_eq!(float_of(&engine, "b", "mod_c", "r"), Some(3.0));
        assert!(engine.has_clipboard());
    }

    #[test]
    fn merge_module_grain_replaces_adds_and_leaves_the_rest() {
        let mut engine = open_draft();
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["a"],
                    "mod_a",
                    &json!({"p": {"type": "float", "value": 1.0}}),
                ),
            )
            .expect("set a mod_a");
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["a"],
                    "mod_b",
                    &json!({"q": {"type": "float", "value": 2.0}}),
                ),
            )
            .expect("set a mod_b");
        engine
            .execute("develop.copy", &json!({"id": "a"}))
            .expect("copy");
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["b"],
                    "mod_a",
                    &json!({"p": {"type": "float", "value": 9.0}}),
                ),
            )
            .expect("set b mod_a");
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["b"],
                    "mod_c",
                    &json!({"r": {"type": "float", "value": 3.0}}),
                ),
            )
            .expect("set b mod_c");
        engine
            .execute(
                "develop.merge",
                &json!({"ids": ["b"], "selection": ["mod_a"]}),
            )
            .expect("merge runs");
        assert_eq!(float_of(&engine, "b", "mod_a", "p"), Some(1.0));
        assert!(
            engine
                .photo_settings("b")
                .expect("snapshot")
                .instances
                .get("mod_b", 0)
                .is_none()
        );
        assert_eq!(float_of(&engine, "b", "mod_c", "r"), Some(3.0));
    }

    #[test]
    fn merge_param_grain_overwrites_only_named_params() {
        let mut engine = open_draft();
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["a"],
                    "mod_a",
                    &json!({"p": {"type": "float", "value": 1.0}, "q": {"type": "float", "value": 1.0}}),
                ),
            )
            .expect("set a");
        engine
            .execute("develop.copy", &json!({"id": "a"}))
            .expect("copy");
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["b"],
                    "mod_a",
                    &json!({"p": {"type": "float", "value": 9.0}, "q": {"type": "float", "value": 9.0}}),
                ),
            )
            .expect("set b");
        engine
            .execute(
                "develop.merge",
                &json!({"ids": ["b"], "selection": ["mod_a.p"]}),
            )
            .expect("merge runs");
        assert_eq!(float_of(&engine, "b", "mod_a", "p"), Some(1.0));
        assert_eq!(float_of(&engine, "b", "mod_a", "q"), Some(9.0));
    }

    #[test]
    fn merge_param_grain_creates_a_missing_instance_with_only_named_params() {
        let mut engine = open_draft();
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["a"],
                    "mod_a",
                    &json!({"p": {"type": "float", "value": 1.0}, "q": {"type": "float", "value": 1.0}}),
                ),
            )
            .expect("set a");
        engine
            .execute("develop.copy", &json!({"id": "a"}))
            .expect("copy");
        engine
            .execute(
                "develop.merge",
                &json!({"ids": ["b"], "selection": ["mod_a.p"]}),
            )
            .expect("merge runs");
        let settings = engine.photo_settings("b").expect("snapshot");
        let instance = settings.instances.get("mod_a", 0).expect("instance");
        assert_eq!(instance.params.len(), 1);
        assert_eq!(instance.params.get("p"), Some(&SettingValue::Float(1.0)));
    }

    #[test]
    fn merge_keeps_the_target_process_and_labels_each_step() {
        let mut engine = open_trio();
        engine
            .execute(
                "develop.set",
                &set_ids_params(
                    &["a"],
                    "mod_a",
                    &json!({"p": {"type": "float", "value": 1.0}}),
                ),
            )
            .expect("set a");
        engine
            .execute("develop.copy", &json!({"id": "a"}))
            .expect("copy");
        for photo in ["b", "c"] {
            let mut settings = (*engine.photo_settings(photo).expect("snapshot")).clone();
            settings.process = lightamer_history::ProcessVersion(0);
            engine
                .stack_mut(photo)
                .expect("stack")
                .commit("test", std::sync::Arc::new(settings));
        }
        let out = engine
            .execute("develop.merge", &json!({"ids": ["b", "c"]}))
            .expect("merge runs");
        assert_eq!(out, json!({"merged": 2}));
        for photo in ["b", "c"] {
            let settings = engine.photo_settings(photo).expect("snapshot");
            assert_eq!(settings.process, lightamer_history::ProcessVersion(0));
            assert_eq!(
                engine.photo_labels(photo).expect("labels").last(),
                Some(&"develop.merge".to_owned())
            );
        }
    }

    #[test]
    fn merge_with_an_empty_clipboard_changes_nothing() {
        let mut engine = open_draft();
        let before = engine.state_digest();
        let err = engine
            .execute("develop.merge", &json!({"ids": ["a"]}))
            .expect_err("empty clipboard fails");
        assert!(matches!(err, CommandError::EmptyClipboard { .. }), "{err}");
        assert_eq!(engine.state_digest(), before);
        assert_eq!(engine.photo_len("a"), Some(1));
    }

    #[test]
    fn merge_rejects_an_unknown_module_in_the_selection() {
        let mut engine = Engine::open_draft(["a", "b"]);
        engine
            .execute("develop.copy", &json!({"id": "a"}))
            .expect("copy");
        let before = engine.state_digest();
        let err = engine
            .execute(
                "develop.merge",
                &json!({"ids": ["b"], "selection": ["__no_such_module__"]}),
            )
            .expect_err("unknown module fails");
        assert!(matches!(err, CommandError::BadParam { .. }), "{err}");
        assert_eq!(engine.state_digest(), before);
    }

    #[test]
    fn merge_rejects_an_unknown_param_in_the_selection() {
        static FIELDS: &[ParamField] = &[ParamField {
            name: "p_ok",
            ty: ParamType::Float,
        }];
        let mut engine = Engine::open_draft(["a", "b"]);
        engine.set_param_lookup(|_| {
            Some(ParamsDesc {
                fields: Some(FIELDS),
            })
        });
        engine
            .execute("develop.copy", &json!({"id": "a"}))
            .expect("copy");
        let before = engine.state_digest();
        let err = engine
            .execute(
                "develop.merge",
                &json!({"ids": ["b"], "selection": ["mod_a.p_nope"]}),
            )
            .expect_err("unknown param fails");
        assert!(matches!(err, CommandError::BadParam { .. }), "{err}");
        assert_eq!(engine.state_digest(), before);
    }
}
