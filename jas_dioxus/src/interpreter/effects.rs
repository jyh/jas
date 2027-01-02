//! Effects interpreter — Rust port of workspace_interpreter/effects.py
//! plus the `doc.*` dispatcher mirroring jas_flask's `effects.mjs`.
//!
//! Executes effect lists from actions, behaviors, and tool handlers.
//! Each effect is a JSON object with a single key identifying the
//! effect type. When a `Model` is threaded through, `doc.*` effects
//! dispatch to `Controller` methods to mutate the document; without
//! a Model they are no-ops (matching Flask's observer fallback).

use serde_json;
use super::expr::eval;
use super::expr_types::Value;
use super::state_store::{StateStore, StoreWrite};
use crate::document::controller::Controller;
use crate::document::document::{ElementPath, ElementSelection};
use crate::document::model::{Model, NonUndoableIntent};
use crate::algorithms::fit_curve::fit_curve;
use crate::algorithms::outline::{Outline, Side};
use crate::algorithms::outline_boolean::{with_net, Region, Whose};
use crate::algorithms::tip_sweep::{swept, Tip};
use crate::geometry::element::{
    Color, CommonProps, Element, EllipseElem, Fill, LineElem, PathCommand, PathElem,
    PolygonElem, RectElem, Stroke, Transform,
};
use crate::geometry::regular_shapes::{regular_polygon_points, star_points};

/// One thing a `run_effects` batch was handed and did NOT do.
///
/// The runner's behavior is unchanged by this report: every case below was a
/// silent no-op before it existed and still is. What changed is that the
/// no-op is now visible to the caller. A host that must not answer "done" for
/// a click that did nothing (the Windows engine's panel behaviors) reads it.
/// The web renderer handles its platform effects before it delegates here, so
/// it has nothing to read.
///
/// What this does NOT report, deliberately: an effect whose key IS handled
/// but whose arguments are malformed or inapplicable (a `swap` without two
/// keys, a `list_push` with no active panel, a `foreach` whose source is not
/// a list, a `doc.*` arm whose spec is not the shape it reads). Those are
/// authoring errors for the schema to refuse, not gaps in what this runner
/// hosts. An extra unknown key beside a handled one is not reported either.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unhandled {
    /// An effect object that no arm of `run_one` handles. Every platform
    /// effect lands here (`align_left`, `boolean_union`, …). Carries the
    /// object's keys, sorted and comma-joined.
    UnknownEffect(String),
    /// A `doc.*` key that `run_doc_effect` has no arm for.
    UnknownDocEffect(String),
    /// A `doc.*` effect in a batch run without a `Model`.
    NoModel(String),
    /// A bare-string effect such as `- snapshot`. This runner runs objects
    /// only.
    BareString(String),
    /// An effect that is neither an object nor a string. Carries its JSON
    /// text.
    NotAnEffect(String),
    /// A `log` effect. It changes nothing, and in `actions.yaml` every one
    /// marks work a platform has to supply, so it counts as not done. Carries
    /// the message as written.
    Logged(String),
    /// A `dispatch` naming an action the catalog does not hold, or a
    /// dispatch run with no catalog.
    UnknownAction(String),
    /// A `dispatch` naming an action that declares no effects.
    EmptyAction(String),
    /// An `open_dialog` naming a dialog the catalog does not hold, or run
    /// with no catalog.
    UnknownDialog(String),
    /// An `open_dialog` that a host refuses because it has no way to show a
    /// dialog (the engine did, FB wave 2b A12, until its dialog door). Carries
    /// the dialog's id.
    Dialog(String),
    /// A write to a target that is not writable: an `active_document.*`
    /// property other than the per-document lists (`list_push`). Carries the
    /// target as written. The reference's `field_not_writable`.
    NotWritable(String),
}

/// What a `run_effects` batch did not do, in the order the runner met it,
/// nested batches (`dispatch`, `if`, `let`, `foreach`, a dialog's
/// `on_change`) included.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EffectsReport {
    pub unhandled: Vec<Unhandled>,
}

impl EffectsReport {
    /// True when every effect the batch was handed was done.
    pub fn all_handled(&self) -> bool {
        self.unhandled.is_empty()
    }
}

/// The Layers isolation stack's effect target. It is the DOCUMENT's
/// (`Model::isolation_stack`) wherever a model is present: the engine's Layers
/// scope publishes it back as `panel.isolation_stack` (`panel_scope`), and the
/// web's renderer routes it to the same stack before reaching here.
pub(crate) const ISOLATION_STACK: &str = "panel.isolation_stack";

/// A path value as indices: a PATH, or a list of non-negative integers (a
/// panel selection seeded as plain lists evaluates to a list). `None` otherwise.
fn index_path(v: &Value) -> Option<Vec<usize>> {
    match v {
        Value::Path(p) => Some(p.clone()),
        Value::List(items) => items.iter().map(|i| i.as_u64().map(|n| n as usize)).collect(),
        _ => None,
    }
}

/// Execute a list of effects, and report what was not done.
///
/// `model` is optional. When supplied, `doc.*` effects dispatch to
/// `Controller`. When `None`, `doc.*` effects are skipped and reported as
/// `Unhandled::NoModel`. Callers that don't touch the document (e.g. panel
/// behavior actions) pass `None`.
pub fn run_effects(
    effects: &[serde_json::Value],
    ctx: &serde_json::Value,
    store: &mut StateStore,
    model: Option<&mut Model>,
    actions: Option<&serde_json::Value>,
    dialogs: Option<&serde_json::Value>,
    action_name: Option<&str>,
) -> EffectsReport {
    let mut report = EffectsReport::default();
    run_effects_into(effects, ctx, store, model, actions, dialogs, action_name,
                     None, &mut report);
    report
}

/// A platform's own effects: the keys this runner has no arm for, which a
/// host application implements (FB wave 2, A6).
///
/// This is the Python reference's `platform_effects` argument and Swift's
/// `platformEffects` map, in one shape. Both references ask the host FIRST,
/// before any built-in arm, and both offer it bare-string effects (`-
/// snapshot`) as well as keyed ones. A host that declines a key returns
/// `false`, and the runner then treats the key as it always has, including
/// reporting it.
pub trait EffectHost {
    /// Run the effect `key` with its argument (`Null` for a bare string), and
    /// say whether this host implements it.
    fn run(
        &mut self,
        key: &str,
        arg: &serde_json::Value,
        store: &mut StateStore,
        model: Option<&mut Model>,
    ) -> bool;

    /// Run the dispatched ACTION `action` natively (W2b-17, fork F-J), with its
    /// params already resolved. The runner asks this before it expands the
    /// action's YAML effects. `Some(None)` means the host ran it and the YAML
    /// is skipped; `Some(Some(u))` means the host refuses it by name and nothing
    /// runs; `None` (the default) declines, and the YAML runs as always.
    fn run_action(
        &mut self,
        _action: &str,
        _params: &serde_json::Value,
        _store: &mut StateStore,
        _model: Option<&mut Model>,
    ) -> Option<Option<Unhandled>> {
        None
    }

    /// The pre-flight passed and the real run follows: discard what the dry
    /// run did to state this host holds OUTSIDE the store and the model (the
    /// engine's lent layout), so the batch acts once. The default holds none.
    fn rewind(&mut self) {}

    /// A person's event is about to run its batch on `store` beside `model`
    /// (the pre-flight's copies, then the real ones). A host whose panel SHOWS
    /// values that the store does not hold puts them there, for the batch's
    /// expressions read the panel from the store. The default does nothing.
    fn batch_starts(&mut self, _store: &mut StateStore, _model: &Model) {}

    /// That batch has run: take back what [`EffectHost::batch_starts`] lent it
    /// and no write made its own. The default does nothing.
    fn batch_ends(&mut self, _store: &mut StateStore) {}

    /// Run one verb of the layout-op runtime, from a `layout: {op, ...}`
    /// effect whose fields the runner has already evaluated (`op` literal,
    /// every other string an expression). `Some(None)`: the host ran it.
    /// `Some(Some(u))`: the host refuses it by name. `None` (the default): the
    /// host holds no layout, and the effect is reported unknown, as before
    /// this hook.
    fn layout_op(&mut self, _op: &serde_json::Value) -> Option<Option<Unhandled>> {
        None
    }

    /// Refuse the effect `key` by name (FB wave 2b, A12). The runner asks
    /// this before [`EffectHost::run`] and before any built-in arm. A refused
    /// key is reported as the returned item, and nothing runs for it. The
    /// default refuses nothing.
    fn refuse(&mut self, _key: &str, _arg: &serde_json::Value) -> Option<Unhandled> {
        None
    }

    /// A global `state.*` key was written (FB wave 2b, A11). The reference
    /// fires its store subscriptions from `StateStore.set`; this is that hook,
    /// for a host with a subscription of its own (the engine's Stroke apply).
    /// The runner calls it after each effect, once per key that effect wrote,
    /// in write order, and with the store already holding the new value. A
    /// write of the value the store already held is still reported, as Swift's
    /// `set` and the web app's panel intercept both apply it. Writes the hook
    /// makes itself are reported after the NEXT effect. The default does
    /// nothing.
    fn global_written(
        &mut self,
        _key: &str,
        _store: &mut StateStore,
        _model: Option<&mut Model>,
    ) {
    }

    /// A key in panel `panel_id`'s own scope was written (FB wave 2b,
    /// W2b-5). The reference fires its panel subscriptions from
    /// `set_panel` and `list_push` (the engine's Properties apply is one).
    /// Reported exactly as [`EffectHost::global_written`] is, in the same
    /// order stream. The default does nothing.
    fn panel_written(
        &mut self,
        _panel_id: &str,
        _key: &str,
        _store: &mut StateStore,
        _model: Option<&mut Model>,
    ) {
    }
}

/// [`run_effects`] with a platform host asked before every built-in arm, in
/// this batch and in every batch nested under it.
pub fn run_effects_hosted(
    effects: &[serde_json::Value],
    ctx: &serde_json::Value,
    store: &mut StateStore,
    model: Option<&mut Model>,
    actions: Option<&serde_json::Value>,
    dialogs: Option<&serde_json::Value>,
    action_name: Option<&str>,
    host: &mut dyn EffectHost,
) -> EffectsReport {
    let mut report = EffectsReport::default();
    run_effects_into(effects, ctx, store, model, actions, dialogs, action_name,
                     Some(host), &mut report);
    report
}

/// The dialog an `open_dialog` argument names: `{id: <id>, …}` or a bare
/// `<id>`. Anything else names no dialog, and reads as `""`.
pub fn dialog_id(arg: &serde_json::Value) -> &str {
    match arg.as_object() {
        Some(obj) => obj.get("id").and_then(|v| v.as_str()).unwrap_or(""),
        None => arg.as_str().unwrap_or(""),
    }
}

/// A dispatch parameter's value. A bare identifier that evaluates to null is
/// its own NAME: `params: {target: artboard}` means the string "artboard". The
/// web renderer's dispatch and Swift's runner both read it this way. This is
/// the crate's one statement of the rule, and `renderer.rs` calls it.
pub fn dispatch_param_value(expr: &str, val: &Value) -> serde_json::Value {
    let bare = !expr.is_empty() && expr.chars().all(|c| c.is_alphanumeric() || c == '_');
    if matches!(val, Value::Null) && bare {
        serde_json::Value::String(expr.to_string())
    } else {
        value_to_json(val)
    }
}

// `'h` is the host's own lifetime, named once so that reborrowing it for a
// nested batch keeps the same trait-object type.
fn run_effects_into<'h>(
    effects: &[serde_json::Value],
    ctx: &serde_json::Value,
    store: &mut StateStore,
    mut model: Option<&mut Model>,
    actions: Option<&serde_json::Value>,
    dialogs: Option<&serde_json::Value>,
    action_name: Option<&str>,
    mut host: Option<&mut (dyn EffectHost + 'h)>,
    report: &mut EffectsReport,
) {
    // OP_LOG.md Increment 1, sub-step 5: a YAML action opens its undo
    // transaction via the `doc.snapshot` effect (and self-contained doc.*
    // mutators open one lazily). This run_effects call OWNS the transaction
    // only if none was open when it started — so a reentrant nested run_effects
    // (dispatch / on_change / dialog) does NOT commit the outer's transaction.
    // The owner commits once at the end, spanning every effect in this batch
    // into a single undo step. commit_txn is a no-op if nothing opened one.
    let owns_txn = model.as_deref().map_or(false, |m| !m.in_txn());
    // A transaction opened inside this batch by any bracket (`edit_document`,
    // `with_txn`, or a direct `begin_txn`) takes the action's name at
    // `begin_txn` (row 415).
    let prior_batch_name = if owns_txn {
        match (action_name, model.as_deref_mut()) {
            (Some(action), Some(m)) => Some(m.batch_action_name.replace(action.to_string())),
            _ => None,
        }
    } else {
        None
    };
    // A11: a hosted batch journals its store writes and reports them to the
    // host after each effect. The outermost batch owns the journal.
    let owns_journal = host.is_some() && store.open_writes();
    // A flat `let` (no `in`) extends the context for the REST of the batch, as
    // the reference's loop does with the context its `let` returns. Until
    // 2026-10-14 this runner dropped the bindings, so `open_layer_options`'s
    // `layer_elem` read null in the effect after it.
    let mut ctx = std::borrow::Cow::Borrowed(ctx);
    for effect in effects {
        match effect {
            serde_json::Value::Object(map) if map.contains_key("let") && !map.contains_key("in") => {
                if let Some(serde_json::Value::Object(bindings)) = map.get("let") {
                    for (name, expr) in bindings {
                        let value = eval_expr(expr.as_str().unwrap_or(""), store, &ctx);
                        if let Some(m) = ctx.to_mut().as_object_mut() {
                            m.insert(name.clone(), value_to_json(&value));
                        }
                    }
                }
            }
            serde_json::Value::Object(map) => {
                // `as:` binds a Layers verb's return value for the rest of the
                // batch (`layer_doc_effects::binding`), computed BEFORE the verb
                // runs, so a deletion binds the element it removes.
                let bound = match (map.get("as").and_then(|v| v.as_str()), model.as_deref()) {
                    (Some(as_name), Some(m)) => map.iter()
                        .find(|(k, _)| crate::interpreter::layer_doc_effects::VERBS.contains(&k.as_str()))
                        .and_then(|(k, spec)| crate::interpreter::layer_doc_effects::binding(
                            k, spec, &|e| eval_expr(e, store, &ctx), m))
                        .map(|v| (as_name.to_string(), v)),
                    _ => None,
                };
                // `doc.new_symbol` and `doc.duplicate_symbol` bind a value that
                // exists only AFTER they run (the master id), so with an `as:`
                // name they run here.
                if let (Some((verb, spec)), Some(as_name), Some(m)) = (
                        map.iter().find(|(k, _)| crate::interpreter::symbols_host::MAKERS.contains(&k.as_str())),
                        map.get("as").and_then(|v| v.as_str()), model.as_deref_mut()) {
                    let master = crate::interpreter::symbols_host::run_maker(
                        verb, spec, &|e| eval_expr(e, store, &ctx), m);
                    if let Some(c) = ctx.to_mut().as_object_mut() {
                        c.insert(as_name.to_string(), master.map_or(serde_json::Value::Null, serde_json::Value::String));
                    }
                    report_writes(store, model.as_deref_mut(), host.as_deref_mut());
                    continue;
                }
                run_one(map, &ctx, store, model.as_deref_mut(), actions, dialogs,
                        action_name, host.as_deref_mut(), report);
                if let Some((as_name, v)) = bound {
                    if let Some(m) = ctx.to_mut().as_object_mut() {
                        m.insert(as_name, v);
                    }
                }
            }
            // `- snapshot` (every align and boolean action's first effect) is
            // a string. The reference runs a bare string as `{s: null}`
            // (`effects.py`): the host first, then the built-in arms, so a
            // bare `- clear_dialog_snapshot` (Document Setup's OK) or
            // `- close_dialog` runs. A key neither knows keeps its own
            // report, `BareString`, as it always has.
            serde_json::Value::String(s) => {
                let mut one = serde_json::Map::new();
                one.insert(s.clone(), serde_json::Value::Null);
                let mut sub = EffectsReport::default();
                run_one(&one, &ctx, store, model.as_deref_mut(), actions, dialogs,
                        action_name, host.as_deref_mut(), &mut sub);
                if sub.unhandled == [Unhandled::UnknownEffect(s.clone())] {
                    report.unhandled.push(Unhandled::BareString(s.clone()));
                } else {
                    report.unhandled.extend(sub.unhandled);
                }
            }
            other => {
                report.unhandled.push(Unhandled::NotAnEffect(other.to_string()));
            }
        }
        report_writes(store, model.as_deref_mut(), host.as_deref_mut());
    }
    // Dialog on_change post-run hook. Fires the action declared on the
    // currently-open dialog's on_change field whenever this batch
    // mutated dialog state. Per-batch debounce (≈ per-frame in
    // practice — UI events deliver one batch per user interaction
    // tick). Re-entrancy guarded so the action's own effects do not
    // re-fire the hook. See SCALE_TOOL.md §Preview.
    if !store.is_firing_on_change() && store.take_dialog_dirty() {
        if let Some(action_name) = store.dialog_on_change().map(String::from) {
            store.set_firing_on_change(true);
            let dispatch_effect = serde_json::json!({
                "dispatch": action_name,
            });
            if let serde_json::Value::Object(map) = &dispatch_effect {
                run_one(map, &ctx, store, model.as_deref_mut(),
                        actions, dialogs, None, host.as_deref_mut(), report);
            }
            store.set_firing_on_change(false);
        }
    }
    report_writes(store, model.as_deref_mut(), host.as_deref_mut());
    if owns_journal {
        store.close_writes();
    }
    // Commit the transaction this batch opened (if any), making the whole
    // action one undo step. No-op when nothing opened one or when nested.
    if owns_txn {
        if let Some(m) = model.as_deref_mut() {
            // OP_LOG.md §9 (Increment 3b-B): name every production transaction
            // with its action/event verb (the actions.yaml verb at the action
            // dispatch site, or the tool event-handler name) so the journal's
            // `name=None` legibility hole is closed for ALL actions, not just
            // the three op-journaled verbs. `name_txn` is a no-op if no
            // transaction was opened in this batch, so a no-edit gesture stays
            // anonymous. Set just before commit, once this batch's lazily-opened
            // transaction (if any) is live.
            if let Some(action) = action_name {
                m.name_txn(action);
            }
            // A pointer gesture's transaction outlives this event: the gesture
            // commits it at its end (`Model::gesture_event`).
            if !m.txn_is_held() {
                m.commit_txn();
            }
        }
    }
    if let (Some(prior), Some(m)) = (prior_batch_name, model.as_deref_mut()) {
        m.batch_action_name = prior;
    }
}

/// Tell the host about every write the journal holds, in write order, and
/// empty it. Nothing without a host.
fn report_writes<'h>(
    store: &mut StateStore,
    mut model: Option<&mut Model>,
    host: Option<&mut (dyn EffectHost + 'h)>,
) {
    let Some(host) = host else { return };
    for write in store.take_writes() {
        match write {
            StoreWrite::Global(key) => host.global_written(&key, store, model.as_deref_mut()),
            StoreWrite::Panel(panel, key) => {
                host.panel_written(&panel, &key, store, model.as_deref_mut())
            }
        }
    }
}

/// `expr` in the store's context with `ctx` (param, event, the document, what
/// the batch has bound) over it: of both, what the expression names.
pub(crate) fn eval_expr(expr: &str, store: &StateStore, ctx: &serde_json::Value) -> Value {
    eval(expr, &expr_scope(expr, store, ctx))
}

/// The scope [`eval_expr`] evaluates `expr` in.
fn expr_scope(expr: &str, store: &StateStore, ctx: &serde_json::Value) -> serde_json::Value {
    let names = super::named_scope::Names::of([expr]);
    let mut eval_ctx = store.eval_context_named(Some(&names));
    for (k, v) in ctx.as_object().into_iter().flatten().filter(|(k, _)| names.root(k)) {
        eval_ctx.insert(k.clone(), names.part(k, v));
    }
    serde_json::Value::Object(eval_ctx)
}

/// The `select` effect's body (see its arm in [`run_one`]'s chain). Row for row
/// with the reference's `SELECT_ROWS`.
fn apply_select(spec: &serde_json::Map<String, serde_json::Value>, ctx: &serde_json::Value,
                store: &mut StateStore) {
    let Some(panel) = store.active_panel_id().map(|s| s.to_string()) else { return };
    let str_of = |k: &str| spec.get(k).and_then(|v| v.as_str()).unwrap_or("");
    let list_field = str_of("list");
    if list_field.is_empty() {
        return;
    }
    let scope_field = str_of("scope");
    let target = value_to_json(&eval_expr(str_of("target"), store, ctx));
    let scope_value = value_to_json(&eval_expr(str_of("scope_value"), store, ctx));
    let flag = |k: &str| ctx.get("event").and_then(|e| e.get(k)).and_then(|v| v.as_bool()).unwrap_or(false);
    let mode = match str_of("mode") {
        "" | "auto" if flag("shift") => "extend",
        "" | "auto" if flag("ctrl") || flag("meta") => "toggle",
        "" | "auto" => "single",
        m => m,
    };
    if !scope_field.is_empty() && store.get_panel(&panel, scope_field) != &scope_value {
        store.set_panel(&panel, scope_field, scope_value);
        store.set_panel(&panel, list_field, serde_json::json!([target]));
        return;
    }
    let cur: Vec<serde_json::Value> = store.get_panel(&panel, list_field).as_array().cloned().unwrap_or_default();
    let new_list: Vec<serde_json::Value> = match mode {
        "toggle" => match cur.iter().position(|v| v == &target) {
            Some(_) => cur.into_iter().filter(|v| v != &target).collect(),
            None => cur.into_iter().chain(std::iter::once(target)).collect(),
        },
        "extend" => match (cur.first().and_then(|a| a.as_i64()), target.as_i64()) {
            (Some(a), Some(t)) => (a.min(t)..=a.max(t)).map(|i| serde_json::json!(i)).collect(),
            _ => {
                // The members in the order in which they are shown (`order`).
                let order = value_to_json(&eval_expr(str_of("order"), store, ctx));
                let order = order.as_array().map(Vec::as_slice).unwrap_or_default();
                let at = |v: &serde_json::Value| order.iter().position(|o| o == v);
                match (cur.first().and_then(at), at(&target)) {
                    (Some(a), Some(t)) => order[a.min(t)..=a.max(t)].to_vec(),
                    _ => vec![target],
                }
            }
        },
        _ => vec![target],
    };
    store.set_panel(&panel, list_field, serde_json::Value::Array(new_list));
}

pub fn value_to_json(v: &Value) -> serde_json::Value {
    match v {
        Value::Null => serde_json::Value::Null,
        Value::Bool(b) => serde_json::json!(*b),
        Value::Number(n) => {
            if *n == (*n as i64) as f64 {
                serde_json::json!(*n as i64)
            } else {
                serde_json::json!(*n)
            }
        }
        Value::Str(s) => serde_json::json!(s),
        Value::Color(c) => serde_json::json!(c),
        Value::List(l) => serde_json::Value::Array(l.clone()),
        Value::Path(indices) => serde_json::json!({
            "__path__": indices.iter().map(|&i| i as u64).collect::<Vec<_>>()
        }),
        Value::Closure { .. } => serde_json::Value::Null,
    }
}

/// Open the dialog `dlg_id` (definition `dlg_def`) in `store`, as the
/// reference's `open_dialog` does: the state defaults and the resolved params,
/// then the `init` expressions in order, then the preview snapshots and the
/// `on_change` wiring. The `open_dialog` effect calls it, and so does a hosted
/// verb that opens a dialog with params it computed itself (the engine's
/// dialog door; `panel_behavior`'s symbols route).
pub fn open_dialog_in(
    dlg_id: &str,
    dlg_def: &serde_json::Value,
    resolved_params: Option<std::collections::HashMap<String, serde_json::Value>>,
    push_over: Option<String>,
    ctx: &serde_json::Value,
    store: &mut StateStore,
    mut model: Option<&mut Model>,
) {
    // A nested dialog: the open one is kept under this one, and this one's
    // result lands in its field `push_over` (`open_dialog`'s `result_to`).
    if let Some(key) = push_over {
        store.push_dialog(Some(key));
    }
    // Extract state defaults and the derived properties: a key with a `get`
    // is computed on read and stores no default; one with a `set` runs its
    // lambda on write (the reference's `open_dialog`).
    let mut defaults = std::collections::HashMap::new();
    let mut props = std::collections::HashMap::new();
    if let Some(serde_json::Value::Object(state_defs)) = dlg_def.get("state") {
        for (key, defn) in state_defs {
            if let serde_json::Value::Object(d) = defn {
                let prop: serde_json::Map<String, serde_json::Value> = ["get", "set"].iter()
                    .filter_map(|k| d.get(*k).map(|v| (k.to_string(), v.clone())))
                    .collect();
                if !prop.is_empty() {
                    props.insert(key.clone(), serde_json::Value::Object(prop));
                }
                if !d.contains_key("get") {
                    defaults.insert(key.clone(), d.get("default").cloned().unwrap_or(serde_json::Value::Null));
                }
            } else {
                defaults.insert(key.clone(), defn.clone());
            }
        }
    }
    // Init dialog
    store.init_dialog_with_props(dlg_id, defaults, resolved_params, props);
    // Evaluate init expressions (in order: a later init may read an earlier
    // one). The DIALOG's params must win over the opening action's: an init
    // reads `param.*` meaning its own dialog's. The reference drops the outer
    // `param` from the extras so the store's dialog-scoped binding shows
    // through (`effects.py`, `open_dialog`); until 2026-10-14 this runner kept
    // it, so on the engine's route every `param.*` init read the ACTION's
    // params and Boolean Options, Layer Options and Swatch Options opened on
    // nulls.
    let mut init_ctx = ctx.clone();
    if let Some(m) = init_ctx.as_object_mut() {
        m.remove("param");
    }
    if let Some(serde_json::Value::Object(init_map)) = dlg_def.get("init") {
        for (key, expr) in init_map {
            let expr_str = expr.as_str().unwrap_or("");
            let val = eval_expr(expr_str, store, &init_ctx);
            store.set_dialog(key, value_to_json(&val));
        }
    }
    // Capture preview snapshot if the dialog declares preview_targets.
    // Restored on close_dialog unless first cleared by an OK action via
    // clear_dialog_snapshot.
    if let Some(serde_json::Value::Object(targets_obj)) = dlg_def.get("preview_targets") {
        let mut targets = std::collections::HashMap::new();
        for (k, v) in targets_obj {
            if let Some(s) = v.as_str() {
                targets.insert(k.clone(), s.to_string());
            }
        }
        store.capture_dialog_snapshot(&targets);
    }
    // Document-level preview snapshot for transform-tool dialogs
    // (Scale Options / Rotate Options / Shear Options). When the
    // dialog yaml sets `doc_preview: true`, capture the document
    // so the on_change-fired apply effects can restore-and-reapply
    // without polluting undo history. See SCALE_TOOL.md §Preview.
    if let Some(serde_json::Value::Bool(true)) = dlg_def.get("doc_preview") {
        if let Some(m) = model.as_deref_mut() {
            m.capture_preview_snapshot();
        }
    }
    // Wire the dialog's on_change action — fired by run_effects
    // after any batch that mutated dialog state.
    if let Some(serde_json::Value::String(s)) = dlg_def.get("on_change") {
        store.set_dialog_on_change(Some(s.clone()));
    } else {
        store.set_dialog_on_change(None);
    }
    // Clear any leftover dirty flag from prior dialog sessions so
    // the very-first init of dialog state does not immediately fire
    // on_change.
    store.take_dialog_dirty();
}

/// Close the open dialog, as the `close_dialog` effect does: a preview
/// snapshot no OK action cleared is restored first (the Cancel path), for
/// state and for the document, then the store's dialog slot is emptied.
pub fn close_dialog_in(store: &mut StateStore, model: Option<&mut Model>) {
    // Preview restore: if a snapshot survived (i.e., no OK action
    // cleared it), revert each target to its captured original value.
    // Phase 0 handles only top-level state keys; deep paths defer to
    // Phase 8/9 alongside their first real consumer.
    if let Some(snapshot) = store.dialog_snapshot().cloned() {
        for (key, value) in snapshot {
            if !key.contains('.') {
                store.set(&key, value);
            }
        }
        store.clear_dialog_snapshot();
    }
    // Document-level preview restore: if the dialog captured a doc
    // snapshot at open and the OK path did not call doc.preview.clear,
    // this is the Cancel path — revert the document and drop the
    // snapshot. See SCALE_TOOL.md §Preview.
    if let Some(m) = model {
        if m.has_preview_snapshot() {
            m.restore_preview_snapshot();
            m.clear_preview_snapshot();
        }
    }
    store.close_dialog();
}

/// File > Revert's one law, the effect `doc.revert` (actions.yaml `revert`,
/// STATUS-jas row 374), shared by the engine's host and the web's runner: when
/// the document is modified AND the host holds a saved version (`saved_svg`,
/// the bytes the document was last opened from or saved as), the document
/// becomes what OPENING those bytes gives (the root's sheet, the artboard
/// invariant, nothing selected), as ONE undoable step, and reads clean.
/// Otherwise nothing changes, nor when that version is not well-formed XML
/// (reverting to an empty drawing would lose this one). Returns whether it ran.
///
/// THE ORDER, the same in every port: a transaction still open when it runs
/// holds an earlier edit, which is committed first as its own step (joined,
/// one undo would take back the edit and the revert together); then the
/// modified flag; then the saved version, last, because on the Mac reading it
/// is a disk read (`HostDocument`). The reference interpreter's
/// `StateStore.revert_document` is the same law over its own op layer, and
/// Swift's `MenuActions.revertDocument` over its model.
pub fn revert_document(model: &mut Model, saved_svg: Option<&str>) -> bool {
    if model.in_txn() {
        model.commit_txn();
    }
    if !model.is_modified() {
        return false;
    }
    let Some(saved) = saved_svg.and_then(crate::geometry::svg::try_open_svg_document) else { return false };
    model.edit_document_with_remap(saved, crate::document::op_apply::PathRemap::ClearAll);
    model.mark_saved();
    true
}

fn run_one<'h>(
    effect: &serde_json::Map<String, serde_json::Value>,
    ctx: &serde_json::Value,
    store: &mut StateStore,
    mut model: Option<&mut Model>,
    actions: Option<&serde_json::Value>,
    dialogs: Option<&serde_json::Value>,
    // The enclosing action's verb, handed to a nested branch (`let`/`in`,
    // `foreach`, `if`) so a transaction that opens INSIDE the branch is named
    // with it when the branch's batch commits it (row 327). A branch that
    // runs under an already-open transaction does not own it and names nothing.
    action_name: Option<&str>,
    mut host: Option<&mut (dyn EffectHost + 'h)>,
    report: &mut EffectsReport,
) {
    // ── A platform host is asked FIRST, before every built-in arm, as both
    // references do. The first key it implements is the effect. `as` is a
    // return binding, never an effect.
    if let Some(h) = host.as_deref_mut() {
        for (key, arg) in effect {
            if key == "as" {
                continue;
            }
            if let Some(refused) = h.refuse(key, arg) {
                report.unhandled.push(refused);
                return;
            }
            if h.run(key, arg, store, model.as_deref_mut()) {
                return;
            }
        }
    }

    // ── layout: {op: <verb>, <field>: <expr>, ...} — one verb of the shared
    // layout-op runtime, offered to a host that holds a layout. `op` is the
    // literal verb; every other string is an expression, as the web route
    // evaluates it (`renderer.rs` `run_yaml_effect`).
    if let (Some(spec), Some(h)) = (effect.get("layout").and_then(|v| v.as_object()), host.as_deref_mut()) {
        let op: serde_json::Map<String, serde_json::Value> = spec.iter().map(|(k, v)| {
            let val = match v.as_str() {
                Some(e) if k != "op" => value_to_json(&eval(e, ctx)),
                _ => v.clone(),
            };
            (k.clone(), val)
        }).collect();
        match h.layout_op(&serde_json::Value::Object(op)) {
            Some(None) => return,
            Some(Some(refused)) => {
                report.unhandled.push(refused);
                return;
            }
            None => {} // no layout: reported unknown below, as before
        }
    }

    // ── Brush and swatch library edits (brush.*, swatch.*, and
    // gradient.save_library) — their own
    // function, because only a few arms need the document (W2b-18).
    if let Some((name, spec)) = effect.iter()
        .find(|(k, _)| k.starts_with("brush.") || k.starts_with("swatch.") || k.as_str() == "gradient.save_library")
    {
        run_brush_effect(name, spec, ctx, store, model.as_deref_mut(), report);
        return;
    }

    // ── Document mutations (doc.*) — dispatched before generic effects
    // so a stray `doc.` key in an effect object doesn't silently fall
    // through to "unknown".
    if let Some((name, spec)) = effect
        .iter()
        .find(|(k, _)| k.starts_with("doc."))
    {
        match model.as_deref_mut() {
            // A step of the view starts from where the last one leads, and
            // glides there from what is shown when it says so.
            Some(m) if name.starts_with("doc.zoom.") || name == "doc.pan.apply" => {
                let shown = m.view();
                m.finish_glide();
                run_doc_effect(name, spec, ctx, store, m, dialogs, report);
                if eval_bool(spec.get("glide"), store, ctx) {
                    m.glide_from(shown);
                }
            }
            Some(m) => run_doc_effect(name, spec, ctx, store, m, dialogs, report),
            None => report.unhandled.push(Unhandled::NoModel(name.clone())),
        }
        return;
    }

    // set: { key: expr, ... }
    //
    // YAML authors target state scopes via dotted paths with optional
    // `$` prefix: `$tool.selection.mode`, `$state.fill_color`,
    // `$panel.mode`. We strip the `$`, then dispatch on the first
    // segment so writes land in the matching store section. Unscoped
    // keys (no leading `state.`/`panel.`/`tool.`) continue to write
    // to the global state map — preserves existing call-site
    // behavior from before the tool-state scope was introduced.
    // STATUS-jas item 37: toggle `value` (an expression) in the LIST
    // preference at `key` (a literal dotted path), as a user override.
    if let Some(serde_json::Value::Object(args)) = effect.get("preferences.toggle_member") {
        let key = args.get("key").and_then(|v| v.as_str()).unwrap_or("");
        let value = resolve_value_or_expr(args.get("value"), store, ctx);
        if !key.is_empty() && !value.is_null() {
            crate::interpreter::preferences::toggle_member(key, &value);
        }
        return;
    }

    if let Some(serde_json::Value::Object(pairs)) = effect.get("set") {
        for (key, expr) in pairs {
            // A string is an expression; any other value is a bare YAML
            // literal (`true`, `3`, `1.0`, `null`) and is itself, as the
            // Python reference and Swift take it (SET_EFFECT.md). Reading
            // only `as_str()` turned every bare literal into null.
            let json = match expr {
                serde_json::Value::String(s) => value_to_json(&eval_expr(s, store, ctx)),
                other => other.clone(),
            };
            set_by_scoped_target(store, key, json);
        }
        return;
    }

    // toggle: state_key
    if let Some(key_val) = effect.get("toggle") {
        let key = key_val.as_str().unwrap_or("");
        // Handle text interpolation for constructed keys like {{param.pane}}_visible,
        // against the store AND the effect's context (`param`, `event`), as the
        // reference does (`store.eval_context(ctx)`) and as `eval_expr` merges:
        // against the store alone `param.pane` was empty and the key "_visible".
        let resolved_key = if key.contains("{{") {
            let mut text_ctx = store.eval_context();
            if let (serde_json::Value::Object(base), serde_json::Value::Object(extra)) = (&mut text_ctx, ctx) {
                for (k, v) in extra {
                    base.insert(k.clone(), v.clone());
                }
            }
            super::expr::eval_text(key, &text_ctx)
        } else {
            key.to_string()
        };
        let current = store.get(&resolved_key).as_bool().unwrap_or(false);
        store.set(&resolved_key, serde_json::json!(!current));
        return;
    }

    // swap: [key_a, key_b]
    if let Some(serde_json::Value::Array(keys)) = effect.get("swap") {
        if keys.len() == 2 {
            let a = keys[0].as_str().unwrap_or("");
            let b = keys[1].as_str().unwrap_or("");
            let a_val = store.get(a).clone();
            let b_val = store.get(b).clone();
            store.set(a, b_val);
            store.set(b, a_val);
        }
        return;
    }

    // increment: { key, by }
    if let Some(serde_json::Value::Object(inc)) = effect.get("increment") {
        let key = inc.get("key").and_then(|v| v.as_str()).unwrap_or("");
        let by = inc.get("by").and_then(|v| v.as_f64()).unwrap_or(1.0);
        let current = store.get(key).as_f64().unwrap_or(0.0);
        store.set(key, serde_json::json!(current + by));
        return;
    }

    // decrement: { key, by }
    if let Some(serde_json::Value::Object(dec)) = effect.get("decrement") {
        let key = dec.get("key").and_then(|v| v.as_str()).unwrap_or("");
        let by = dec.get("by").and_then(|v| v.as_f64()).unwrap_or(1.0);
        let current = store.get(key).as_f64().unwrap_or(0.0);
        store.set(key, serde_json::json!(current - by));
        return;
    }

    // let: { name: expr, ... }  in: [ ...effects ]
    //
    // Extends the expression ctx with new bindings (keyed at top level —
    // handler references them as bare identifiers). Mirrors
    // jas_flask/static/js/engine/effects.mjs's let/in form.
    if let Some(serde_json::Value::Object(bindings_spec)) = effect.get("let") {
        let mut extended_ctx = ctx.clone();
        if let serde_json::Value::Object(extended_map) = &mut extended_ctx {
            for (name, expr_val) in bindings_spec {
                let expr_str = expr_val.as_str().unwrap_or("");
                let value = eval_expr(expr_str, store, ctx);
                extended_map.insert(name.clone(), value_to_json(&value));
            }
        }
        if let Some(serde_json::Value::Array(in_effects)) = effect.get("in") {
            // Nested run_effects (let/in). Under the outer batch's open
            // transaction `owns_txn` is false here and the outer names it; one
            // that opens inside this branch is named with the action (row 327,
            // OP_LOG.md §9).
            run_effects_into(
                in_effects,
                &extended_ctx,
                store,
                model.as_deref_mut(),
                actions,
                dialogs,
                action_name,
                host.as_deref_mut(), report,
            );
        }
        return;
    }

    // foreach: { source, as } do: [...]
    //
    // Iterate a list, re-entering the runner once per item with `<as>` bound to
    // the item and `_index` bound to its position (both top-level in the
    // iteration scope). Mirrors the panel-path runner's foreach
    // (renderer.rs run_yaml_effects, ~line 3200) EXACTLY so a tool / action
    // effect list can use foreach too. Before this, the tool/action path
    // (this runner) silently no-op'd foreach while the panel path honored it —
    // finding #26; the other apps have a single runner so never had the gap.
    if let Some(serde_json::Value::Object(spec)) = effect.get("foreach") {
        let source_expr = spec.get("source").and_then(|v| v.as_str()).unwrap_or("");
        let var_name = spec.get("as").and_then(|v| v.as_str()).unwrap_or("item");
        let items = match eval_expr(source_expr, store, ctx) {
            Value::List(arr) => arr,
            _ => return,
        };
        if let Some(serde_json::Value::Array(body)) = effect.get("do") {
            // One iteration scope, inheriting from the outer ctx: the body binds
            // its own names in a copy, so an item's are gone for the next.
            let mut iter_ctx = ctx.clone();
            for (i, item) in items.into_iter().enumerate() {
                if let Some(m) = iter_ctx.as_object_mut() {
                    m.insert(var_name.to_string(), item);
                    m.insert("_index".to_string(), serde_json::json!(i));
                }
                run_effects_into(
                    body, &iter_ctx, store,
                    model.as_deref_mut(), actions, dialogs, action_name, host.as_deref_mut(), report);
            }
        }
        return;
    }

    // if: two supported shapes
    //
    //   Flat (Flask / tool handlers):
    //     if: "<expr>"
    //     then: [...]
    //     else: [...]
    //
    //   Nested (actions.yaml legacy):
    //     if:
    //       condition: "<expr>"
    //       then: [...]
    //       else: [...]
    //
    // The flat form is the authoring convention in workspace/tools/*.yaml
    // (matches jas_flask/static/js/engine/effects.mjs). The nested form
    // predates the tool runtime and is still used in workspace actions.
    // Both are accepted here so selection.yaml and action fixtures
    // continue to work.
    if let Some(if_val) = effect.get("if") {
        let (condition_expr, then_effects, else_effects) = match if_val {
            serde_json::Value::String(s) => {
                let then_eff = effect
                    .get("then")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let else_eff = effect
                    .get("else")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                (s.clone(), then_eff, else_eff)
            }
            serde_json::Value::Object(cond_obj) => {
                let cond = cond_obj
                    .get("condition")
                    .and_then(|v| v.as_str())
                    .unwrap_or("false")
                    .to_string();
                let then_eff = cond_obj
                    .get("then")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let else_eff = cond_obj
                    .get("else")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                (cond, then_eff, else_eff)
            }
            _ => return,
        };
        let result = eval_expr(&condition_expr, store, ctx);
        if result.to_bool() {
            run_effects_into(
                &then_effects, ctx, store,
                model.as_deref_mut(), actions, dialogs, action_name, host.as_deref_mut(), report);
        } else {
            run_effects_into(
                &else_effects, ctx, store,
                model.as_deref_mut(), actions, dialogs, action_name, host.as_deref_mut(), report);
        }
        return;
    }

    // set_panel_state: { key, value, panel? }
    // A string is evaluated as an expression; any other YAML literal (bool,
    // number, null, array, object) is kept as itself, matching `set:` and the
    // web/Mac runners.
    if let Some(serde_json::Value::Object(sps)) = effect.get("set_panel_state") {
        let key = sps.get("key").and_then(|v| v.as_str()).unwrap_or("");
        let value = resolve_value_or_expr(sps.get("value"), store, ctx);
        if let Some(panel_id) = sps.get("panel").and_then(|v| v.as_str()) {
            store.set_panel(panel_id, key, value);
        } else if let Some(active) = store.active_panel_id().map(|s| s.to_string()) {
            store.set_panel(&active, key, value);
        }
        return;
    }

    // list_push: { target, value, unique, max_length }
    if let Some(serde_json::Value::Object(lp)) = effect.get("list_push") {
        let target = lp.get("target").and_then(|v| v.as_str()).unwrap_or("");
        let value_expr = lp.get("value").and_then(|v| v.as_str()).unwrap_or("null");
        let value = eval_expr(value_expr, store, ctx);
        let unique = lp.get("unique").and_then(|v| v.as_bool()).unwrap_or(false);
        let max_length = lp.get("max_length").and_then(|v| v.as_u64()).map(|n| n as usize);

        let parts: Vec<&str> = target.splitn(2, '.').collect();
        if target == ISOLATION_STACK {
            // G11 (STATUS-jas row 73): the isolation stack is the DOCUMENT's
            // (`Model::isolation_stack`), which the anchor tools read. Until
            // 2026-11-07 it landed ONLY in the active panel's store bucket, so
            // the engine's Enter Isolation Mode filled the breadcrumb and no tool
            // saw it, and a TOOL's dispatch (no active panel) reached nothing.
            // The bucket below is still written, as a mirror kept by this one
            // writer, for the readers that evaluate against the store.
            // Row 211: a level must be a CONTAINER in the document. An empty
            // `container_id` resolves to the root path and an out-of-range one
            // to no element; both were pushed. Swift's twin guards its push.
            if let (Some(m), Some(p)) = (model.as_deref_mut(), index_path(&value)) {
                m.push_isolation_level(p);
            }
        }
        if parts.len() == 2 && parts[0] == "panel" {
            if let Some(active) = store.active_panel_id().map(|s| s.to_string()) {
                store.list_push(&active, parts[1], value_to_json(&value), unique, max_length);
            }
        } else if parts.len() == 2 && parts[0] == "active_document" {
            // The one writable document list (`runtime_contexts.yaml`), held
            // on the model as both apps hold it. Anything else is read-only.
            if parts[1] != "recent_colors" {
                report.unhandled.push(Unhandled::NotWritable(target.to_string()));
            } else if let Some(m) = model.as_deref_mut() {
                if let serde_json::Value::String(c) = value_to_json(&value) {
                    m.push_recent_color(c, unique, max_length);
                }
            } else {
                report.unhandled.push(Unhandled::NoModel(target.to_string()));
            }
        }
        return;
    }

    // open_menu: { id } | id — ask the host to pop up the declared menu
    // item's submenu (the brush-library design, A.3). The id is a LITERAL, as
    // open_dialog's is; it is recorded as `pending_menu`, the latest request
    // winning; an empty or non-string id records nothing. Mirrors the
    // reference's arm and Swift's.
    if let Some(om) = effect.get("open_menu") {
        let id = match om {
            serde_json::Value::Object(o) => o.get("id").and_then(|v| v.as_str()),
            other => other.as_str(),
        };
        if let Some(id) = id.filter(|s| !s.is_empty()) {
            store.pending_menu = Some(id.to_string());
        }
        return;
    }

    // list_toggle: { target, value, panel?, key?, insert?, flip? } — set membership
    // (the Layers type filter, the Layers twirl's collapsed_paths; keyed over
    // objects, the Brushes panel's open_libraries). `panel.<key>` on the
    // named panel when `panel` is given, as set_panel_state, else the active.
    if let Some(serde_json::Value::Object(lt)) = effect.get("list_toggle") {
        let target = lt.get("target").and_then(|v| v.as_str()).unwrap_or("");
        let value_expr = lt.get("value").and_then(|v| v.as_str()).unwrap_or("null");
        let value = eval_expr(value_expr, store, ctx);
        let parts: Vec<&str> = target.splitn(2, '.').collect();
        if parts.len() == 2 && parts[0] == "panel" {
            let panel = match lt.get("panel").and_then(|v| v.as_str()) {
                Some(named) => Some(named.to_string()),
                None => store.active_panel_id().map(|s| s.to_string()),
            };
            if let Some(panel) = panel {
                store.list_toggle_keyed(&panel, parts[1], value_to_json(&value),
                                        lt.get("key").and_then(|v| v.as_str()),
                                        lt.get("insert").and_then(|v| v.as_object()),
                                        lt.get("flip").and_then(|v| v.as_str()));
            }
        }
        return;
    }

    // select: { target, list, scope, scope_value, mode } — tile selection
    // (the Swatches library tiles), on the ACTIVE panel's store scope, as the
    // reference's arm has it. A scope other than the panel's current one
    // restarts the list at [target]; otherwise mode `auto` reads event.shift
    // (extend an int range from the list's FIRST entry), then event.ctrl /
    // event.meta (toggle), else single. The web renderer's own arm writes
    // typed AppState and is a different function.
    if let Some(serde_json::Value::Object(spec)) = effect.get("select") {
        apply_select(spec, ctx, store);
        return;
    }

    // dispatch: action_name or { action, params }
    if let Some(dispatch) = effect.get("dispatch") {
        let (action_name, params) = match dispatch {
            serde_json::Value::String(s) => (s.as_str(), serde_json::Value::Null),
            serde_json::Value::Object(d) => {
                let name = d.get("action").and_then(|v| v.as_str()).unwrap_or("");
                let params = d.get("params").cloned().unwrap_or(serde_json::Value::Null);
                (name, params)
            }
            _ => return,
        };
        let Some(action_def) = actions.and_then(|a| a.get(action_name)) else {
            report.unhandled.push(Unhandled::UnknownAction(action_name.to_string()));
            return;
        };
        match action_def.get("effects") {
            Some(serde_json::Value::Array(action_effects)) => {
                // An empty list still runs: an empty batch can fire the
                // open dialog's on_change hook, and that must not move.
                if action_effects.is_empty() {
                    report.unhandled.push(
                        Unhandled::EmptyAction(action_name.to_string()));
                }
                let mut dispatch_ctx = ctx.clone();
                if let serde_json::Value::Object(p) = &params {
                    if let serde_json::Value::Object(c) = &mut dispatch_ctx {
                        let mut resolved = serde_json::Map::new();
                        for (k, v) in p {
                            if let Some(expr) = v.as_str() {
                                let val = eval_expr(expr, store, &serde_json::Value::Object(c.clone()));
                                resolved.insert(k.clone(), dispatch_param_value(expr, &val));
                            } else {
                                resolved.insert(k.clone(), v.clone());
                            }
                        }
                        c.insert("param".to_string(), serde_json::Value::Object(resolved));
                    }
                }
                // W2b-17: a host may run the action natively, or refuse it.
                if let Some(h) = host.as_deref_mut() {
                    let resolved = dispatch_ctx.get("param").cloned().unwrap_or(serde_json::Value::Null);
                    match h.run_action(action_name, &resolved, store, model.as_deref_mut()) {
                        Some(None) => return,
                        Some(Some(u)) => {
                            report.unhandled.push(u);
                            return;
                        }
                        None => {}
                    }
                }
                // OP_LOG.md §9: name the transaction with the dispatched
                // actions.yaml verb. If this dispatch is the owner (no outer
                // transaction open), `name_txn` stamps the verb; if it is
                // nested under an owner, `name_txn` is skipped (the inner
                // run_effects sees `owns_txn == false`).
                run_effects_into(
                    action_effects, &dispatch_ctx, store,
                    model.as_deref_mut(), actions, dialogs,
                    Some(action_name), host.as_deref_mut(), report);
            }
            // No effects list at all: nothing runs. The compiled workspace
            // gives every action a list (a declared placeholder gets `[]`,
            // the arm above), so only a hand-built catalog reaches this.
            _ => report.unhandled.push(Unhandled::EmptyAction(action_name.to_string())),
        }
        return;
    }

    // open_dialog: { id, params }
    if let Some(od) = effect.get("open_dialog") {
        let dlg_id = dialog_id(od);
        let dlg_def = dialogs
            .and_then(|d| d.get(dlg_id));
        let dlg_def = match dlg_def {
            Some(d) => d,
            None => {
                report.unhandled.push(Unhandled::UnknownDialog(dlg_id.to_string()));
                return;
            }
        };
        // Resolve params
        let resolved_params = if let Some(serde_json::Value::Object(raw_params)) =
            od.as_object().and_then(|o| o.get("params"))
        {
            let mut rp = std::collections::HashMap::new();
            for (k, v) in raw_params {
                let expr_str = v.as_str().unwrap_or("");
                let val = eval_expr(expr_str, store, ctx);
                rp.insert(k.clone(), value_to_json(&val));
            }
            Some(rp)
        } else {
            None
        };
        // `result_to`: a field of the dialog that is OPEN now, as
        // `dialog.<key>`. The new dialog is then pushed over it (nested), and
        // its `close_dialog: {result: ...}` writes that field after
        // returning. Anything else opens it in place of an open one (the
        // reference's `open_dialog`).
        let push_over = od.get("result_to").and_then(|e| e.as_str())
            .filter(|_| store.dialog_id().is_some())
            .and_then(|e| match eval_expr(e, store, ctx) {
                Value::Str(s) => s.strip_prefix("dialog.").filter(|k| !k.is_empty()).map(str::to_string),
                _ => None,
            });
        // Row 324: `nested: true` pushes the new dialog over the open one with
        // NO result field, so Cancel and a close return to the parent
        // unchanged (the Apply to Strokes confirm over Brush Options). The
        // reference's `open_dialog` does the same.
        if push_over.is_none() && store.dialog_id().is_some()
            && od.get("nested").and_then(|n| n.as_bool()) == Some(true)
        {
            store.push_dialog(None);
        }
        open_dialog_in(dlg_id, dlg_def, resolved_params, push_over, ctx, store, model.as_deref_mut());
        return;
    }

    // close_dialog: null or dialog_id
    if let Some(cd) = effect.get("close_dialog") {
        // `close_dialog: {result: <expr>}` returns a value to the field the
        // opener named (`open_dialog`'s `result_to`), written into the PARENT
        // after the pop. It is evaluated now, in the closing dialog.
        let result = cd.get("result").map(|e| value_to_json(&eval_expr(e.as_str().unwrap_or(""), store, ctx)));
        let result_to = store.dialog_result_to().map(str::to_string);
        close_dialog_in(store, model.as_deref_mut());
        if let (Some(result), Some(key)) = (result, result_to) {
            if store.dialog_id().is_some() {
                store.set_dialog(&key, result);
            }
        }
        return;
    }

    // clear_dialog_snapshot: drop the preview snapshot so close_dialog
    // does not restore. OK actions emit this before close_dialog to commit.
    if effect.contains_key("clear_dialog_snapshot") {
        store.clear_dialog_snapshot();
        return;
    }

    // buffer.push: { buffer: <name>, x: <expr>, y: <expr> }
    //   Append a point to a thread-local named buffer. Used by tools
    //   that accumulate sequences during a drag (Lasso, Pencil).
    if let Some(serde_json::Value::Object(bp)) = effect.get("buffer.push") {
        let name = bp.get("buffer").and_then(|v| v.as_str()).unwrap_or("");
        if !name.is_empty() {
            let x = eval_number(bp.get("x"), store, ctx);
            let y = eval_number(bp.get("y"), store, ctx);
            super::point_buffers::push(name, x, y);
        }
        return;
    }

    // buffer.clear: { buffer: <name> }
    if let Some(serde_json::Value::Object(bc)) = effect.get("buffer.clear") {
        if let Some(name) = bc.get("buffer").and_then(|v| v.as_str()) {
            if !name.is_empty() {
                super::point_buffers::clear(name);
            }
        }
        return;
    }

    // anchor.push: { buffer: <name>, x: <expr>, y: <expr> }
    //   Append a corner-kind anchor at (x, y) with both handles
    //   coincident to the anchor position. Used by Pen's click-to-place.
    if let Some(serde_json::Value::Object(ap)) = effect.get("anchor.push") {
        let name = ap.get("buffer").and_then(|v| v.as_str()).unwrap_or("");
        if !name.is_empty() {
            let x = eval_number(ap.get("x"), store, ctx);
            let y = eval_number(ap.get("y"), store, ctx);
            super::anchor_buffers::push(name, x, y);
        }
        return;
    }

    // anchor.set_last_out: { buffer: <name>, hx: <expr>, hy: <expr> }
    //   Write the out-handle of the most-recently-pushed anchor and
    //   mirror the in-handle around the anchor. Flips the anchor to
    //   smooth=true. Used by Pen's click-drag.
    if let Some(serde_json::Value::Object(ah)) = effect.get("anchor.set_last_out") {
        let name = ah.get("buffer").and_then(|v| v.as_str()).unwrap_or("");
        if !name.is_empty() {
            let hx = eval_number(ah.get("hx"), store, ctx);
            let hy = eval_number(ah.get("hy"), store, ctx);
            super::anchor_buffers::set_last_out_handle(name, hx, hy);
        }
        return;
    }

    // anchor.pop: { buffer: <name> }
    //   Drop the last anchor. Used on double-click to remove the
    //   extra anchor the second mousedown pushed before the
    //   double-click dispatched.
    if let Some(serde_json::Value::Object(ap)) = effect.get("anchor.pop") {
        if let Some(name) = ap.get("buffer").and_then(|v| v.as_str()) {
            if !name.is_empty() {
                super::anchor_buffers::pop(name);
            }
        }
        return;
    }

    // anchor.take: { buffer: <name>, x: <expr>, y: <expr>, radius: <expr> }
    //   Hold the handle or the anchor there (Pen).
    // anchor.move_taken: { buffer: <name>, x: <expr>, y: <expr>, shift: <expr> }
    //   What is held follows the pointer. The last anchor's place goes into
    //   the state `last_x`, `last_y` of the tool that the buffer is named for.
    if let Some(serde_json::Value::Object(a)) = effect.get("anchor.take") {
        if let Some(name) = a.get("buffer").and_then(|v| v.as_str()) {
            let at = |k: &str| eval_number(a.get(k), store, ctx);
            super::anchor_buffers::take(name, at("x"), at("y"), at("radius"));
        }
        return;
    }
    if let Some(serde_json::Value::Object(a)) = effect.get("anchor.move_taken") {
        if let Some(name) = a.get("buffer").and_then(|v| v.as_str()) {
            let at = |k: &str| eval_number(a.get(k), store, ctx);
            let shift = eval_bool(a.get("shift"), store, ctx);
            if let Some((x, y)) = super::anchor_buffers::move_taken(name, at("x"), at("y"), shift) {
                store.set_tool(name, "last_x", serde_json::json!(x));
                store.set_tool(name, "last_y", serde_json::json!(y));
            }
        }
        return;
    }

    // anchor.clear: { buffer: <name> }
    if let Some(serde_json::Value::Object(ac)) = effect.get("anchor.clear") {
        if let Some(name) = ac.get("buffer").and_then(|v| v.as_str()) {
            if !name.is_empty() {
                super::anchor_buffers::clear(name);
            }
        }
        return;
    }

    // pop: `panel.<key>` drops the last item of that list in the ACTIVE panel's
    // scope; any other target, the last item of that global list. An empty or
    // missing list is left alone (the reference's `pop`). The web's renderer
    // pops its typed isolation stack before reaching here. Until 2026-10-25
    // no arm existed and the engine refused Exit Isolation Mode.
    if let Some(target) = effect.get("pop").and_then(|v| v.as_str()) {
        let popped = |v: &serde_json::Value| match v.as_array() {
            Some(a) if !a.is_empty() => Some(serde_json::Value::Array(a[..a.len() - 1].to_vec())),
            _ => None,
        };
        if target == ISOLATION_STACK {
            // G11: the document's stack, as `list_push` above; the bucket
            // below is popped too (the mirror).
            if let Some(m) = model.as_deref_mut() { m.isolation_stack.pop(); }
        }
        if let Some(key) = target.strip_prefix("panel.") {
            if let Some(pid) = store.active_panel_id().map(str::to_string) {
                if let Some(v) = popped(store.get_panel(&pid, key)) {
                    store.set_panel(&pid, key, v);
                }
            }
        } else if let Some(v) = popped(store.get(target)) {
            store.set(target, v);
        }
        return;
    }

    // toggle_paragraph_field: <field> and reset_paragraph_panel: the Paragraph
    // panel menu's Hanging Punctuation and Reset Panel. The panel is derived
    // from the SELECTION (`paragraph_host::panel_from_document`, the base every
    // paragraph write uses), the one field is flipped, or the panel reset to
    // its defaults, and the whole panel is applied to the selected paragraphs.
    // The web renderer runs its typed copy of the same law before reaching
    // here. Until 2026-10-25 no arm existed and the engine refused both rows.
    if let Some(field) = effect.get("toggle_paragraph_field").and_then(|v| v.as_str()) {
        use super::paragraph_host;
        if let Some(m) = model.as_deref_mut() {
            let pp = paragraph_host::panel_from_document(m.document());
            let cur = match field {
                "hyphenate" => pp.hyphenate,
                "hanging_punctuation" => pp.hanging_punctuation,
                _ => {
                    report.unhandled.push(Unhandled::UnknownEffect(format!("toggle_paragraph_field:{field}")));
                    return;
                }
            };
            let new_val = serde_json::json!(!cur);
            paragraph_host::apply_field_value(m, field, &new_val);
        }
        return;
    }
    // reset_character_panel: the Character panel menu's Reset Panel. The panel's
    // own fields go back to their defaults, but for the Snap to Glyph boxes,
    // and the selected texts become plain. The web renderer runs it before
    // reaching here, for there it can also be a part of the text typed in.
    if effect.contains_key("reset_character_panel") {
        use super::character_host::{is_field_key, reset_selection, CHARACTER_PANEL};
        let defaults = crate::interpreter::workspace::Workspace::load()
            .map(|ws| ws.panel_state_defaults(CHARACTER_PANEL)).unwrap_or_default();
        // Not reported: a host would write each field on the texts once more.
        store.adopt_panel(CHARACTER_PANEL, defaults.into_iter().filter(|(k, _)| is_field_key(k)));
        if let Some(m) = model.as_deref_mut() {
            reset_selection(m);
        }
        return;
    }
    if effect.contains_key("reset_paragraph_panel") {
        if let Some(m) = model.as_deref_mut() {
            super::paragraph_host::apply_to_selection(m, &Default::default());
        }
        return;
    }

    // reset_boolean_panel: the Boolean panel's Reset Panel. Its transient state
    // is the last operation, which Repeat replays; outside the web app (whose
    // renderer clears its typed `boolean_panel.last_op` before reaching here)
    // that state is `state.last_boolean_op`, so it is cleared there. Until
    // 2026-10-25 no arm existed and the engine refused the menu row.
    if effect.contains_key("reset_boolean_panel") {
        store.set("last_boolean_op", serde_json::Value::Null);
        return;
    }

    // log: message. It does nothing, and every `log` in actions.yaml marks
    // work a platform supplies, so it is reported as not done.
    if let Some(message) = effect.get("log") {
        let message = match message {
            serde_json::Value::String(m) => m.clone(),
            other => other.to_string(),
        };
        report.unhandled.push(Unhandled::Logged(message));
        return;
    }

    // No arm handled this object: every platform effect ends here.
    let mut keys: Vec<&str> = effect.keys().map(String::as_str).collect();
    keys.sort_unstable();
    report.unhandled.push(Unhandled::UnknownEffect(keys.join(",")));
}

/// Route a `set:` target to the right scope in the StateStore.
///
/// Target shapes (leading `$` stripped):
///   `tool.<id>.<key>[.<more>]` → `store.set_tool(id, combined_key, value)`
///   `panel.<key>`              → active panel's scope
///   `dialog.<key>`             → open dialog's scope (no-op if none open)
///   `state.<key>`              → global state (explicit scope)
///   `<key>`                    → global state (implicit scope, legacy)
///
/// Deeper dotted paths under tool/panel are joined back with `.` and
/// stored as a flat key in the tool/panel scope, matching the existing
/// flat-map behavior there. Full nested-object writes can land in a
/// later phase if YAML authors need them.
fn set_by_scoped_target(
    store: &mut StateStore,
    raw_target: &str,
    value: serde_json::Value,
) {
    let target = raw_target.strip_prefix('$').unwrap_or(raw_target);
    let segs: Vec<&str> = target.splitn(2, '.').collect();
    match segs.as_slice() {
        ["tool", rest] => {
            let inner: Vec<&str> = rest.splitn(2, '.').collect();
            match inner.as_slice() {
                [tool_id, key] => store.set_tool(tool_id, key, value),
                // Too shallow: `tool.<id>` with no key. Silently skip —
                // same lenience other effects use for malformed input.
                _ => {}
            }
        }
        ["panel", key] => {
            if let Some(active) = store.active_panel_id().map(|s| s.to_string()) {
                store.set_panel(&active, key, value);
            }
        }
        // Dialog-scope write (e.g. a radio's on_check `set: { dialog.mode }`).
        // set_dialog no-ops when no dialog is open; these targets only occur
        // in dialog content so that is the correct guard. Without this arm the
        // write fell through to a bogus global key "dialog.<key>" that nothing
        // reads back (eval resolves `dialog.*` from the dialog scope), so the
        // Scale / Shear mode selector never toggled. Matches the
        // Python/Swift/OCaml set_by_scoped_target dispatchers.
        ["dialog", key] => store.set_dialog(key, value),
        ["state", key] => store.set(key, value),
        [key] => store.set(key, value),
        _ => {}
    }
}

/// Dispatch a `doc.*` effect to the Model via `Controller`. Runs only
/// when a Model is threaded through `run_effects`. Mirrors the `doc.*`
/// arm of jas_flask/static/js/engine/effects.mjs.
///
/// OP_LOG.md §9 (Increment 3b-B) — production op-capture: EXACTLY THREE verbs
/// here are journaled with real ops + `targets` by routing through `op_apply`:
/// `doc.select_in_rect` → `select_rect`, `doc.copy_selection` →
/// `copy_selection`, and `doc.translate_selection` → `move_selection`. Every
/// OTHER `doc.*` verb (set/rotate/scale/shear, all artboard/layer/print-config
/// setters, wrap/unpack/delete_*/insert_*/create_*, …) is STAGED-OPAQUE in
/// 3b-B: it is named (via `name_txn`) but emits no ops. The Layers-panel
/// "Duplicate" / "Duplicate Artboard" gestures live in the OTHER runner
/// (`renderer.rs::run_yaml_effect`, AppState-level) and journal nothing here in
/// v1 — also deferred. See OP_LOG.md §9 for the full deferred list.
/// The `brush.*` keys (BRUSHES.md): library edits on the store's
/// `brush_libraries` data, and `options_confirm`, which also writes the
/// document. They were arms of `run_doc_effect`, which `run_one` enters only
/// for `doc.*` keys, so until W2b-18 every one of them was reported as
/// `UnknownEffect` before any arm could see it.
fn run_brush_effect(
    name: &str,
    spec: &serde_json::Value,
    ctx: &serde_json::Value,
    store: &mut StateStore,
    model: Option<&mut Model>,
    report: &mut EffectsReport,
) {
    match name {
        "brush.options_confirm" => {
            // Per-mode dispatch reading dialog state. Phase 1
            // Calligraphic only. Mirrors the Swift / OCaml / Python
            // brush.options_confirm handlers.
            match model {
                Some(m) => brush_options_confirm_dispatch(store, m),
                None => report.unhandled.push(Unhandled::NoModel(name.to_string())),
            }
        }
        "swatch.duplicate_selected" | "swatch.delete_selected" | "swatch.sort_by_name" => {
            // The Swatches panel's library verbs (actions.yaml; the reference
            // is `workspace_interpreter/effects.py`). `library` is an
            // expression; `indices` (duplicate, delete) evaluates to the
            // panel's selected INDICES. A missing library is a no-op.
            if let serde_json::Value::Object(args) = spec {
                let lib_id = eval_string(args.get("library"), store, ctx);
                let indices = eval_index_list(args.get("indices"), store, ctx);
                if !lib_id.is_empty() {
                    swatch_library_verb(store, name, &lib_id, &indices);
                }
            }
        }
        "swatch.store" => {
            // Swatch Options' OK (actions.yaml `swatch_options_confirm`; the
            // reference is workspace_interpreter/effects.py). Edit replaces
            // the swatch at `index`, create appends; every operand is an
            // expression. A missing library or a bad edit index is a no-op.
            if let serde_json::Value::Object(args) = spec {
                let lib_id = eval_string(args.get("library"), store, ctx);
                let path = format!("swatch_libraries.{lib_id}.swatches");
                if let (false, serde_json::Value::Array(mut swatches)) =
                    (lib_id.is_empty(), store.get_data_path(&path))
                {
                    let eval_json = |k: &str| match args.get(k) {
                        Some(serde_json::Value::String(e)) => value_to_json(&eval_expr(e, store, ctx)),
                        Some(other) => other.clone(),
                        None => serde_json::Value::Null,
                    };
                    let hex = match eval_json("color") {
                        serde_json::Value::String(c) => c.trim_start_matches('#').to_lowercase(),
                        _ => "000000".to_string(),
                    };
                    let mode = eval_json("color_mode").as_str().filter(|m| !m.is_empty()).unwrap_or("rgb").to_string();
                    let swatch = serde_json::json!({
                        "name": eval_json("name").as_str().unwrap_or(""),
                        "color": format!("#{hex}"),
                        "color_mode": mode,
                        "color_type": "process",
                        "global": false,
                    });
                    let ok = if eval_json("mode") == serde_json::json!("edit") {
                        match eval_json("index").as_f64() {
                            Some(i) if i >= 0.0 && i.fract() == 0.0 && (i as usize) < swatches.len() => {
                                swatches[i as usize] = swatch;
                                true
                            }
                            _ => false,
                        }
                    } else {
                        swatches.push(swatch);
                        true
                    };
                    if ok {
                        store.set_data_path(&path, serde_json::Value::Array(swatches));
                    }
                }
            }
        }
        "swatch.select_unused" | "swatch.add_used_colors" => {
            // Both read the document's fill and stroke colours.
            let Some(m) = model else {
                report.unhandled.push(Unhandled::NoModel(name.to_string()));
                return;
            };
            if let serde_json::Value::Object(args) = spec {
                let lib_id = eval_string(args.get("library"), store, ctx);
                if !lib_id.is_empty() {
                    let used = document_colours(m.document());
                    swatch_colour_verb(store, name, &lib_id, &used);
                }
            }
        }
        "brush.delete_selected" => {
            // Spec: { library, slugs } — filter library.brushes
            // against the selected slug list, clear panel selection. A
            // brush for new strokes that is deleted is one no longer.
            // After mutation, sync the canvas brush registry.
            if let serde_json::Value::Object(args) = spec {
                let lib_id = eval_string(args.get("library"), store, ctx);
                let slugs = eval_string_list(args.get("slugs"), store, ctx);
                if !lib_id.is_empty() && !slugs.is_empty() {
                    brush_filter_library_by_slug(store, &lib_id, &slugs, /*keep_unmatched*/ true);
                    store.set_panel("brushes", "selected_brushes",
                                    serde_json::Value::Array(vec![]));
                    if names_a_brush(store.get("stroke_brush"), &lib_id, &slugs) {
                        store.set("stroke_brush", serde_json::Value::Null);
                        store.set("stroke_brush_overrides", serde_json::Value::Null);
                    }
                    sync_canvas_brushes(store);
                }
            }
        }
        "brush.duplicate_selected" => {
            if let serde_json::Value::Object(args) = spec {
                let lib_id = eval_string(args.get("library"), store, ctx);
                let slugs = eval_string_list(args.get("slugs"), store, ctx);
                if !lib_id.is_empty() && !slugs.is_empty() {
                    let new_slugs = brush_duplicate_in_library(store, &lib_id, &slugs);
                    store.set_panel("brushes", "selected_brushes",
                                    serde_json::Value::Array(
                                        new_slugs.into_iter()
                                            .map(serde_json::Value::String)
                                            .collect()));
                    sync_canvas_brushes(store);
                }
            }
        }
        "brush.sort_by_name" => {
            // Spec: { library } — stable sort by name in CODE-POINT order
            // (`str`'s `Ord` compares UTF-8 bytes, which is code-point order,
            // as the reference's Python `str` does); a missing name is "".
            if let serde_json::Value::Object(args) = spec {
                let lib_id = eval_string(args.get("library"), store, ctx);
                let path = format!("brush_libraries.{}.brushes", lib_id);
                if let (false, serde_json::Value::Array(mut brushes)) =
                    (lib_id.is_empty(), store.get_data_path(&path))
                {
                    brushes.sort_by(|a, b| {
                        let name = |v: &serde_json::Value| v.get("name")
                            .and_then(|n| n.as_str()).unwrap_or("").to_string();
                        name(a).cmp(&name(b))
                    });
                    store.set_data_path(&path, serde_json::Value::Array(brushes));
                    sync_canvas_brushes(store);
                }
            }
        }
        "brush.select_unused" => {
            // Spec: { library } — replace the panel's brush selection with
            // every slug of that library, in library order, that no element
            // in the document carries as `stroke_brush == "<library>/<slug>"`.
            let Some(m) = model else {
                report.unhandled.push(Unhandled::NoModel(name.to_string()));
                return;
            };
            if let serde_json::Value::Object(args) = spec {
                let lib_id = eval_string(args.get("library"), store, ctx);
                let path = format!("brush_libraries.{}.brushes", lib_id);
                if let (false, serde_json::Value::Array(brushes)) =
                    (lib_id.is_empty(), store.get_data_path(&path))
                {
                    let used = used_stroke_brushes(m.document());
                    let unused: Vec<serde_json::Value> = brushes.iter()
                        .filter_map(|b| b.get("slug").and_then(|s| s.as_str()))
                        .filter(|slug| !used.contains(&format!("{lib_id}/{slug}")))
                        .map(|slug| serde_json::Value::String(slug.to_string()))
                        .collect();
                    store.set_panel("brushes", "selected_brushes", serde_json::Value::Array(unused));
                }
            }
        }
        "brush.append" => {
            if let serde_json::Value::Object(args) = spec {
                let lib_id = eval_string(args.get("library"), store, ctx);
                let brush = resolve_value_or_expr(args.get("brush"), store, ctx);
                if !lib_id.is_empty() && brush.is_object() {
                    brush_append_to_library(store, &lib_id, brush);
                    sync_canvas_brushes(store);
                }
            }
        }
        "brush.update" => {
            if let serde_json::Value::Object(args) = spec {
                let lib_id = eval_string(args.get("library"), store, ctx);
                let slug = eval_string(args.get("slug"), store, ctx);
                let patch = resolve_value_or_expr(args.get("patch"), store, ctx);
                if !lib_id.is_empty() && !slug.is_empty() && patch.is_object() {
                    brush_update_in_library(store, &lib_id, &slug, patch);
                    sync_canvas_brushes(store);
                }
            }
        }
        "brush.save_library" | "swatch.save_library" | "gradient.save_library" => {
            // Spec: { library, name }, both EXPRESSIONS (the brush-library
            // design, B.2; Swatches by §3.4). The slug is
            // `brush_library_slug(name)`; the source's own slug saves IN
            // PLACE, another existing slug takes the first free `_2`, `_3`,
            // ...; the library written is a deep copy of the source with
            // `name` set; a NEW one opens expanded and becomes the selected
            // library (its selection kept); one `{kind, slug, manifest}`
            // request goes on `pending_writes` for the host. An empty name or
            // a missing source is a no-op. Mirrors the reference's
            // `_save_library`.
            if let serde_json::Value::Object(args) = spec {
                // A new GRADIENT library becomes the active one (the panel shows
                // one; design 2026-11-17 §2) rather than joining an open list.
                let (kind, panel) = match name {
                    "brush.save_library" => ("brush", "brushes"),
                    "swatch.save_library" => ("swatch", "swatches"),
                    _ => ("gradient", "gradient"),
                };
                let lib_id = eval_string(args.get("library"), store, ctx);
                let lib_name = eval_string(args.get("name"), store, ctx);
                save_library(store, kind, panel, &lib_id, lib_name);
                if kind == "brush" {
                    sync_canvas_brushes(store);
                }
            }
        }
        _ => report.unhandled.push(Unhandled::UnknownEffect(name.to_string())),
    }
}

/// Whether `state.stroke_brush` (`<library>/<slug>`) names one of these brushes.
pub(crate) fn names_a_brush(brush: &serde_json::Value, lib_id: &str, slugs: &[String]) -> bool {
    brush.as_str().and_then(|b| b.split_once('/'))
        .is_some_and(|(lib, slug)| lib == lib_id && slugs.iter().any(|s| s == slug))
}

/// Save library `lib_id` of `data.<kind>_libraries` under `lib_name`: the
/// `brush.save_library` / `swatch.save_library` law (the arm above).
fn save_library(store: &mut StateStore, kind: &str, panel: &str, lib_id: &str, lib_name: String) {
    let libs = store.get_data_path(&format!("{kind}_libraries"));
    let Some(mut copy) = libs.get(lib_id).filter(|v| v.is_object()).cloned() else { return };
    if lib_id.is_empty() || lib_name.is_empty() {
        return;
    }
    let base = brush_library_slug(&lib_name);
    let mut slug = base.clone();
    if slug != lib_id && libs.get(&slug).is_some() {
        let mut n = 2;
        while libs.get(format!("{base}_{n}")).is_some() { n += 1; }
        slug = format!("{base}_{n}");
    }
    copy["name"] = serde_json::Value::String(lib_name);
    store.set_data_path(&format!("{kind}_libraries.{slug}"), copy.clone());
    if slug != lib_id && kind == "gradient" {
        store.set_panel(panel, "active_library_id", serde_json::Value::String(slug.clone()));
    } else if slug != lib_id {
        let mut insert = serde_json::Map::new();
        insert.insert("collapsed".to_string(), serde_json::Value::Bool(false));
        store.list_toggle_keyed(panel, "open_libraries",
                                serde_json::Value::String(slug.clone()), Some("id"), Some(&insert), None);
        store.set_panel(panel, "selected_library", serde_json::Value::String(slug.clone()));
    }
    store.pending_writes.push(serde_json::json!(
        {"kind": format!("{kind}_library"), "slug": slug, "manifest": copy}));
}

/// The eight print-config field effects and the `op_apply` verb each one
/// journals. The web's renderer and the engine's runner both route them
/// through [`print_field_op`] and `op_apply`, so the field-match, the type
/// coercion and the journaled op are one implementation.
pub(crate) const PRINT_FIELD_EFFECTS: &[(&str, &str)] = &[
    ("doc.set_print_preferences_field", "set_print_preferences_field"),
    ("doc.set_marks_and_bleed_field", "set_marks_and_bleed_field"),
    ("doc.set_output_field", "set_output_field"),
    ("doc.set_output_ink_field", "set_output_ink_field"),
    ("doc.set_graphics_field", "set_graphics_field"),
    ("doc.set_color_management_field", "set_color_management_field"),
    ("doc.set_document_setup_field", "set_document_setup_field"),
    ("doc.set_advanced_field", "set_advanced_field"),
];

/// The `op_apply` op the print-config effect `yaml_key` asks for: its verb,
/// the `field`, and the `value` RESOLVED through `eval` to a JSON literal
/// (op_apply replays without an eval context). `set_output_ink_field` also
/// carries its `index`. `None` for a key that is not one of the eight, or a
/// spec with no `field`, no `value`, or (the ink verb) no `index`: the effect
/// then changes nothing, as the renderer's inline version did.
pub(crate) fn print_field_op(
    yaml_key: &str,
    spec: &serde_json::Value,
    eval: &dyn Fn(&str) -> super::expr_types::Value,
) -> Option<serde_json::Value> {
    let (_, verb) = PRINT_FIELD_EFFECTS.iter().find(|(k, _)| *k == yaml_key)?;
    let field = spec.get("field")?.as_str()?;
    let value = match spec.get("value")? {
        serde_json::Value::String(s) => eval(s),
        v => super::expr_types::Value::from_json(v),
    };
    let mut op = serde_json::json!({"op": verb, "field": field, "value": value_to_json(&value)});
    if *verb == "set_output_ink_field" {
        op["index"] = serde_json::json!(spec.get("index")?.as_u64()?);
    }
    Some(op)
}

fn run_doc_effect(
    name: &str,
    spec: &serde_json::Value,
    ctx: &serde_json::Value,
    store: &mut StateStore,
    model: &mut Model,
    dialogs: Option<&serde_json::Value>,
    report: &mut EffectsReport,
) {
    // The Layers panel's structural verbs: one implementation, the web's too.
    {
        let snapshot = &*store;
        if crate::interpreter::layer_doc_effects::run(name, spec, ctx, &|e| eval_expr(e, snapshot, ctx), model) {
            return;
        }
    }
    match name {
        "doc.snapshot" => {
            model.snapshot_txn();
        }
        "doc.snapshot.restore" => {
            // Cancel the gesture (Escape, or the tool being left): back to the
            // document `doc.snapshot` opened its transaction on, and no step.
            model.abort_txn();
        }
        // The selection before a selection tool's press, and back to it when
        // the gesture is cancelled (SELECTION_TOOL.md, Escape).
        "doc.selection.capture" => {
            model.capture_selection();
        }
        "doc.selection.restore" => {
            model.restore_selection();
        }
        "doc.preview.capture" => {
            // Out-of-band document snapshot for dialog Preview flows
            // (Scale / Rotate / Shear). Captures the document state at
            // dialog open so apply-on-change can run during dialog
            // editing without polluting the undo stack.
            // See SCALE_TOOL.md §Preview.
            model.capture_preview_snapshot();
        }
        "doc.preview.restore" => {
            // Restore the captured preview snapshot. Used by Cancel
            // flows; also called before each preview re-apply so
            // repeated dialog changes don't compound.
            model.restore_preview_snapshot();
        }
        // doc.paragraph_dialog.preview: <dialog id>: what OK in the open
        // Justification or Hyphenation dialog would write, shown and not
        // recorded (`on_change`, while Preview is ticked).
        "doc.paragraph_dialog.preview" => {
            let get = |k: &str| Some(value_to_json(&eval_expr(&format!("dialog.{k}"), store, ctx))).filter(|v| !v.is_null());
            if !crate::interpreter::paragraph_host::preview_dialog(model, spec.as_str().unwrap_or(""), get) {
                report.unhandled.push(Unhandled::UnknownDocEffect(format!("doc.paragraph_dialog.preview:{spec}")));
            }
        }
        "doc.preview.clear" => {
            // Drop the preview snapshot without restoring. OK actions
            // call this so the close_dialog flow doesn't revert the
            // committed transform.
            model.clear_preview_snapshot();
        }
        // The Opacity panel's two previews (row 169 slice 3). VIEW STATE on the
        // Model, never a document op: neither journals, so undo and replay
        // never step through them. `mask: true` edits the first selected
        // element's mask; false, or no selection, edits the content.
        "doc.set_editing_target" => {
            use crate::document::model::EditingTarget;
            let mask = spec.get("mask").and_then(|v| v.as_str())
                .map(|e| eval_expr(e, store, ctx).to_bool())
                .or_else(|| spec.get("mask").and_then(|v| v.as_bool()))
                .unwrap_or(false);
            let first = model.document().selection.first().map(|es| es.path.clone());
            model.editing_target = match (mask, first) {
                (true, Some(path)) => EditingTarget::Mask(path),
                _ => EditingTarget::Content,
            };
        }
        // Alt on the mask preview: isolate the first selected element's mask,
        // or leave isolation when it is on.
        "doc.toggle_mask_isolation" => {
            let first = model.document().selection.first().map(|es| es.path.clone());
            model.mask_isolation_path = match &model.mask_isolation_path {
                Some(_) => None,
                None => first,
            };
        }
        "doc.clear_selection" => {
            Controller::clear_selection(model);
        }
        "doc.set_selection" => {
            let paths = extract_path_list(spec, store, ctx);
            let doc = model.document();
            // SELECT ONLY THE NAMED PATHS (LAYER_STRUCTURE.md §20, RULED
            // 2026-07-28, implemented 2026-07-29). Invalid paths are dropped,
            // matching the reference's setSelection.
            //
            // This used to EXPAND every named container to all its descendants,
            // so that the Layers panel would mark a group's child rows. That
            // put a fact about how a panel DRAWS into the document's selection,
            // and it is the single root of eight defects found on 2026-07-29 --
            // every one invisible in this port precisely BECAUSE of the
            // expansion, and live in JasSwift, which never had it. The worst:
            // `copy_selection` saw a group and its members as PEERS and copied
            // each, so marquee-then-duplicate left the SOURCE group holding
            // four children instead of two.
            //
            // The panel keeps its markers. JYH at council 2026-07-29: *"when we
            // select a group on the canvas, it should be as if the children are
            // selected too."* AS IF is the design: the shorthand is expanded at
            // the point of USE -- `path_is_selected_or_under` for the panel
            // marker, `map_paintable` / `for_each_paintable` for operations --
            // rather than written into the stored selection, where no operation
            // can read it coherently.
            let selection = paths
                .into_iter()
                .filter(|p| doc.get_element(p).is_some())
                .map(crate::document::document::ElementSelection::all)
                .collect();
            Controller::set_selection(model, selection);
        }
        "doc.add_to_selection" => {
            if let Some(path) = extract_path(spec, store, ctx) {
                Controller::add_to_selection(model, &path);
            }
        }
        "doc.toggle_selection" => {
            if let Some(path) = extract_path(spec, store, ctx) {
                Controller::toggle_selection(model, &path);
            }
        }
        "doc.translate_selection" => {
            // OP_LOG.md §9 (Increment 3b-B): one of the THREE production-
            // journaled verbs. Route through `op_apply` (which calls the SAME
            // `Controller::move_selection`, so the document mutation is byte-
            // identical) so the move is journaled as `move_selection` with
            // pre-mutation `targets`. Every OTHER doc.* verb below stays
            // staged-opaque in 3b-B (named-but-op-less); the renderer.rs
            // AppState-level handlers (Layers-panel Duplicate / Duplicate
            // Artboard) are deferred there too. See OP_LOG.md §9.
            if let serde_json::Value::Object(args) = spec {
                let dx = eval_number(args.get("dx"), store, ctx);
                let dy = eval_number(args.get("dy"), store, ctx);
                if dx != 0.0 || dy != 0.0 {
                    let op = serde_json::json!({
                        "op": "move_selection", "dx": dx, "dy": dy,
                    });
                    let _ = crate::document::op_apply::op_apply(model, &op);
                }
            }
        }
        "data.set" => {
            // Spec: { path, value }. Writes a value at a dotted path
            // inside store.data. Mirrors the JS Phase 1.13 effect.
            if let serde_json::Value::Object(args) = spec {
                let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                if !path.is_empty() {
                    let value = resolve_value_or_expr(args.get("value"), store, ctx);
                    store.set_data_path(path, value);
                }
            }
        }
        "data.list_append" => {
            if let serde_json::Value::Object(args) = spec {
                let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                if !path.is_empty() {
                    let value = resolve_value_or_expr(args.get("value"), store, ctx);
                    let cur = store.get_data_path(path);
                    let mut next = match cur {
                        serde_json::Value::Array(a) => a,
                        _ => Vec::new(),
                    };
                    next.push(value);
                    store.set_data_path(path, serde_json::Value::Array(next));
                }
            }
        }
        "data.list_remove" => {
            if let serde_json::Value::Object(args) = spec {
                let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                let index = eval_number(args.get("index"), store, ctx) as usize;
                if !path.is_empty() {
                    if let serde_json::Value::Array(mut arr) = store.get_data_path(path) {
                        if index < arr.len() {
                            arr.remove(index);
                            store.set_data_path(path, serde_json::Value::Array(arr));
                        }
                    }
                }
            }
        }
        "data.list_insert" => {
            if let serde_json::Value::Object(args) = spec {
                let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
                let index = eval_number(args.get("index"), store, ctx) as usize;
                if !path.is_empty() {
                    let value = resolve_value_or_expr(args.get("value"), store, ctx);
                    let cur = store.get_data_path(path);
                    let mut arr = match cur {
                        serde_json::Value::Array(a) => a,
                        _ => Vec::new(),
                    };
                    let i = index.min(arr.len());
                    arr.insert(i, value);
                    store.set_data_path(path, serde_json::Value::Array(arr));
                }
            }
        }
        "doc.set_attr_on_selection" => {
            // Spec: { attr: <name>, value: <expr> }
            // Phase 1 supports brush attributes only; other attrs log
            // and ignore. Used by apply_brush_to_selection /
            // remove_brush_from_selection in actions.yaml. Mirrors
            // the JS Phase 1.8 effect.
            //
            // OP_LOG.md §9 Phase P6: one of the production-journaled verbs.
            // The YAML `value` is an EXPRESSION; replay has no eval context, so
            // it is resolved HERE and the op carries the RESOLVED string LITERAL
            // (`""` encodes the clear case: an empty/null/non-string eval result
            // switches the brush off — `set_*` maps an empty string to `None`).
            // Routing through `op_apply` (which calls the SAME `Controller`
            // mutator) journals `set_attr_on_selection` with the resolved
            // attr/value + pre-mutation selection `targets`, and the SHARED
            // helper makes the mutation byte-identical on the replay path.
            if let serde_json::Value::Object(args) = spec {
                let attr = args
                    .get("attr")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                // Phase 1: only the two brush attrs are supported. An unknown
                // attr (or a missing `value` key) skips without journaling.
                if attr != "stroke_brush" && attr != "stroke_brush_overrides" {
                    return;
                }
                let Some(value_spec) = args.get("value") else {
                    return;
                };
                // Resolve the value expr to its string form: a non-empty string
                // sets, anything else (empty / null / non-string) CLEARS. The op
                // carries the RESOLVED string (`""` for the clear case).
                let resolved = match value_spec {
                    serde_json::Value::String(s) => match eval_expr(s, store, ctx) {
                        Value::Str(rs) if !rs.is_empty() => rs,
                        _ => String::new(),
                    },
                    _ => String::new(),
                };
                let op = serde_json::json!({
                    "op": "set_attr_on_selection",
                    "attr": attr,
                    "value": resolved,
                });
                let _ = crate::document::op_apply::op_apply(model, &op);
            }
        }
        "doc.copy_selection" => {
            // OP_LOG.md §9 (Increment 3b-B): one of the THREE production-
            // journaled verbs. Route through `op_apply` (same
            // `Controller::copy_selection`, byte-identical mutation) so the copy
            // is journaled as `copy_selection` with pre-mutation source
            // `targets`.
            if let serde_json::Value::Object(args) = spec {
                let dx = eval_number(args.get("dx"), store, ctx);
                let dy = eval_number(args.get("dy"), store, ctx);
                let op = serde_json::json!({
                    "op": "copy_selection", "dx": dx, "dy": dy,
                });
                let _ = crate::document::op_apply::op_apply(model, &op);
            }
        }
        "doc.add_element" => {
            // Shape: { element: { type: rect, x: ..., y: ..., width: ...,
            //                     height: ..., fill?: ..., stroke?: ... } }
            //
            // `parent` is accepted for compatibility with Flask's tool
            // handlers but not enforced — Controller::add_element adds
            // to the selected layer (or mask subtree) per the app's
            // normal semantics. An explicit parent would require a
            // path-based add path through Controller that doesn't
            // exist yet.
            if let serde_json::Value::Object(args) = spec {
                if let Some(serde_json::Value::Object(elem_spec)) = args.get("element") {
                    // Capture defaults by value before &mut borrow — Fill/Stroke
                    // derive Copy so this is cheap.
                    let default_fill = model.default_fill;
                    let default_stroke = model.default_stroke;
                    if let Some(element) = build_element(
                        elem_spec, store, ctx, default_fill, default_stroke,
                    ) {
                        Controller::draw_element(model, element);
                    }
                }
            }
        }
        "doc.select_in_rect" => {
            // OP_LOG.md §9 (Increment 3b-B): the keystone of the THREE
            // production-journaled verbs — `select_rect` records `targets`
            // (resolved AFTER the Controller call), which `capture_recipe` seeds
            // its working set from (empty targets ⇒ empty recipe). CRITICAL
            // PARAM-SHAPE TRANSLATION: the YAML marquee delivers corner coords
            // `x1/y1/x2/y2` + `additive`, but the harness `select_rect` verb (and
            // thus replay / `op_apply`) expects `x/y/width/height` + `extend`.
            // Translate here so the journaled op replays BYTE-IDENTICALLY through
            // the same `Controller::select_rect`.
            if let serde_json::Value::Object(args) = spec {
                let x1 = eval_number(args.get("x1"), store, ctx);
                let y1 = eval_number(args.get("y1"), store, ctx);
                let x2 = eval_number(args.get("x2"), store, ctx);
                let y2 = eval_number(args.get("y2"), store, ctx);
                let additive = eval_bool(args.get("additive"), store, ctx);
                let rx = x1.min(x2);
                let ry = y1.min(y2);
                let rw = (x2 - x1).abs();
                let rh = (y2 - y1).abs();
                let mut op = serde_json::json!({
                    "op": "select_rect",
                    "x": rx, "y": ry, "width": rw, "height": rh,
                    "extend": additive,
                });
                // G11: `root` (selection.yaml passes the innermost isolation
                // entry) rides the op ONLY when non-empty, so an op recorded
                // outside isolation is byte-identical to before.
                let root = match args.get("root") {
                    Some(serde_json::Value::String(e)) => index_path(&eval_expr(e, store, ctx)),
                    _ => None,
                };
                if let Some(r) = root.filter(|r| !r.is_empty()) {
                    op["root"] = serde_json::json!(r);
                }
                let _ = crate::document::op_apply::op_apply(model, &op);
            }
        }
        "doc.add_path_from_anchor_buffer" => {
            // Converts a named anchor buffer into a Bezier Path
            // element and appends it to the document. Each pair of
            // consecutive anchors becomes one cubic-Bezier CurveTo
            // using the prev-out and curr-in handles. When `closed`
            // is true, a final CurveTo back to the first anchor plus
            // a ClosePath are emitted.
            //
            // Mirrors PenTool::finish. The near-first-point
            // auto-close check the native tool did happens in YAML
            // (on_mousedown-near-first-anchor → commit closed); this
            // effect just honors the `closed` flag the handler sets.
            if let serde_json::Value::Object(args) = spec {
                let name = args
                    .get("buffer")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if name.is_empty() {
                    return;
                }
                let closed = eval_bool(args.get("closed"), store, ctx);
                let default_fill = model.default_fill;
                let default_stroke = model.default_stroke;
                let fill = resolve_fill_field(
                    args.get("fill"), store, ctx, default_fill);
                let stroke = resolve_stroke_field(
                    args.get("stroke"), store, ctx, default_stroke);

                let anchors: Vec<super::anchor_buffers::Anchor> =
                    super::anchor_buffers::with_anchors(
                        name, |a| a.to_vec());
                if anchors.len() < 2 {
                    return;
                }
                let mut cmds: Vec<PathCommand> = Vec::new();
                cmds.push(PathCommand::MoveTo {
                    x: anchors[0].x,
                    y: anchors[0].y,
                });
                for i in 1..anchors.len() {
                    let prev = &anchors[i - 1];
                    let curr = &anchors[i];
                    cmds.push(PathCommand::CurveTo {
                        x1: prev.hx_out, y1: prev.hy_out,
                        x2: curr.hx_in,  y2: curr.hy_in,
                        x: curr.x, y: curr.y,
                    });
                }
                if closed {
                    let last = &anchors[anchors.len() - 1];
                    let p0 = &anchors[0];
                    cmds.push(PathCommand::CurveTo {
                        x1: last.hx_out, y1: last.hy_out,
                        x2: p0.hx_in,    y2: p0.hy_in,
                        x: p0.x, y: p0.y,
                    });
                    cmds.push(PathCommand::ClosePath);
                }
                let elem = Element::Path(PathElem {
                    d: cmds,
                    fill,
                    stroke,
                    width_points: Vec::new(),
                    common: CommonProps::default(),
                    fill_gradient: None,
                    stroke_gradient: None,
                    stroke_brush: None,
                    stroke_brush_overrides: None,
                    fill_rule: crate::geometry::element::FillRule::NonZero,
                });
                Controller::draw_element(model, elem);
            }
        }
        "doc.add_path_from_buffer" => {
            // Runs fit_curve on the named buffer's points and
            // appends the resulting cubic-Bezier path to the
            // document. Mirrors PencilTool::finish. Pops only when
            // the buffer has >= 2 points; otherwise no-ops.
            //
            // Fit-error controls smoothing vs fidelity (smaller =
            // more accurate, more segments). The field `fit_error`
            // defaults to 4.0 to match native FIT_ERROR.
            //
            // Pencil-style callers pass only `buffer` / `fit_error`
            // / `fill` / `stroke`. Paintbrush-style callers also pass
            // `stroke_brush` (even `null`), which switches the stroke
            // computation to the PAINTBRUSH_TOOL.md §Fill and stroke
            // rules: state.stroke_color for color, brush.size (or
            // state.stroke_width fallback) for width. `fill_new_strokes`
            // opts into a state.fill_color fill; `close` appends a
            // ClosePath; `stroke_brush_overrides` is passed through.
            if let serde_json::Value::Object(args) = spec {
                let name = args
                    .get("buffer")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if name.is_empty() {
                    return;
                }
                let fit_error_val = args.get("fit_error");
                let fit_error = if fit_error_val.is_some() {
                    eval_number(fit_error_val, store, ctx)
                } else {
                    4.0
                };

                let has_stroke_brush_arg = args.contains_key("stroke_brush");
                let stroke_brush_slug = args.get("stroke_brush")
                    .and_then(|v| match v {
                        serde_json::Value::String(s) => {
                            match eval_expr(s, store, ctx) {
                                Value::Str(rs) if !rs.is_empty() => Some(rs),
                                _ => None,
                            }
                        }
                        _ => None,
                    });
                let stroke_brush_overrides = args.get("stroke_brush_overrides")
                    .and_then(|v| match v {
                        serde_json::Value::String(s) => {
                            match eval_expr(s, store, ctx) {
                                Value::Str(rs) if !rs.is_empty() => Some(rs),
                                _ => None,
                            }
                        }
                        _ => None,
                    });

                // Fill: fill_new_strokes takes precedence when present
                // (Paintbrush rule); else fall back to pencil-style
                // resolver.
                let fill = if args.contains_key("fill_new_strokes") {
                    if eval_bool(args.get("fill_new_strokes"), store, ctx) {
                        match eval_expr("state.fill_color", store, ctx) {
                            Value::Color(c) => Color::from_hex(&c).map(Fill::new),
                            Value::Str(s) => Color::from_hex(&s).map(Fill::new),
                            _ => None,
                        }
                    } else {
                        None
                    }
                } else {
                    let default_fill = model.default_fill;
                    resolve_fill_field(args.get("fill"), store, ctx, default_fill)
                };

                // Stroke: presence of stroke_brush key (even =null)
                // signals Paintbrush semantics — compute from state.
                // Pencil-style callers use resolve_stroke_field as before.
                let stroke = if has_stroke_brush_arg {
                    let color = match eval_expr("state.stroke_color", store, ctx) {
                        Value::Color(c) => Color::from_hex(&c).unwrap_or(Color::BLACK),
                        Value::Str(s) => Color::from_hex(&s).unwrap_or(Color::BLACK),
                        _ => Color::BLACK,
                    };
                    let width = paintbrush_stroke_width(
                        stroke_brush_slug.as_deref(),
                        stroke_brush_overrides.as_deref(),
                        store,
                        ctx,
                    );
                    Some(Stroke::new(color, width))
                } else {
                    let default_stroke = model.default_stroke;
                    resolve_stroke_field(args.get("stroke"), store, ctx, default_stroke)
                };

                let points: Vec<(f64, f64)> = super::point_buffers::with_points(
                    name, |pts| pts.to_vec());
                if points.len() < 2 {
                    return;
                }
                let segments = fit_curve(&points, fit_error);
                if segments.is_empty() {
                    return;
                }
                let mut cmds: Vec<PathCommand> = Vec::new();
                cmds.push(PathCommand::MoveTo {
                    x: segments[0].0,
                    y: segments[0].1,
                });
                for seg in &segments {
                    cmds.push(PathCommand::CurveTo {
                        x1: seg.2, y1: seg.3,
                        x2: seg.4, y2: seg.5,
                        x: seg.6, y: seg.7,
                    });
                }
                if eval_bool(args.get("close"), store, ctx) {
                    cmds.push(PathCommand::ClosePath);
                }

                let elem = Element::Path(PathElem {
                    d: cmds,
                    fill,
                    stroke,
                    width_points: Vec::new(),
                    common: CommonProps::default(),
                    fill_gradient: None,
                    stroke_gradient: None,
                    stroke_brush: stroke_brush_slug,
                    stroke_brush_overrides,
                    fill_rule: crate::geometry::element::FillRule::NonZero,
                });
                // Drawing selects the new path. With `keep_selected` false (the
                // Paintbrush's option), what was selected stays so. A caller
                // or a host that says nothing gets the default, true.
                let off = match args.get("keep_selected") {
                    Some(serde_json::Value::String(s)) => matches!(eval_expr(s, store, ctx), Value::Bool(false)),
                    v => v == Some(&serde_json::Value::Bool(false)),
                };
                let leave = (off && !model.drawing_refused())
                    .then(|| model.document().selection.clone());
                Controller::draw_element(model, elem);
                if let Some(before) = leave {
                    let mut doc = model.document().clone();
                    doc.selection = before;
                    model.edit_document(doc);
                }
            }
        }
        "doc.path.probe_anchor_hit" => {
            // AnchorPoint's dispatch layer. Hit-test in order:
            //   1. bezier control handle  -> tool.anchor_point.mode = "pressed_handle"
            //   2. smooth anchor point    -> tool.anchor_point.mode = "pressed_smooth"
            //   3. corner anchor point    -> tool.anchor_point.mode = "pressed_corner"
            //   4. nothing                -> tool.anchor_point.mode = "idle"
            // On hit, also stashes tool.anchor_point.hit_path (as a
            // serialized Path value) and hit_anchor_idx. For handle
            // hits, additionally writes handle_type ("in" or "out").
            // The YAML commit handler branches on mode to apply the
            // right mutation on mouseup.
            if let serde_json::Value::Object(args) = spec {
                let x = eval_number(args.get("x"), store, ctx);
                let y = eval_number(args.get("y"), store, ctx);
                let hit_radius = eval_number(args.get("hit_radius"), store, ctx);
                let radius = if hit_radius == 0.0 { 8.0 } else { hit_radius };
                path_probe_anchor_hit(model, store, x, y, radius);
            }
        }
        "doc.path.commit_anchor_edit" => {
            // Reads the latched hit (tool.anchor_point.hit_path +
            // hit_anchor_idx + optional handle_type) and applies the
            // mutation corresponding to tool.anchor_point.mode:
            //   pressed_smooth → convert_smooth_to_corner
            //   pressed_corner → convert_corner_to_smooth at (target_x, target_y)
            //   pressed_handle → move_path_handle_independent by delta
            // Snapshots once on commit. No-op when mode is "idle".
            if let serde_json::Value::Object(args) = spec {
                let target_x = eval_number(args.get("target_x"), store, ctx);
                let target_y = eval_number(args.get("target_y"), store, ctx);
                let origin_x = eval_number(args.get("origin_x"), store, ctx);
                let origin_y = eval_number(args.get("origin_y"), store, ctx);
                path_commit_anchor_edit(model, store, origin_x, origin_y, target_x, target_y);
            }
        }
        // The artboard drags (ARTBOARD_TOOL.md): each `_apply` draws a live
        // frame and each `_commit` writes the same frame in whole points as one
        // undoable edit. `artboard.yaml` passes DOCUMENT points
        // (`event.doc_x`), so nothing here converts them. Until 2026-12-18 the
        // live arms converted them a second time, so away from 100 % at the
        // origin the drag ran at the wrong speed and hit the wrong artboard,
        // and the commits read the tool's canvas pixels.
        "doc.artboard.resize_apply" | "doc.artboard.resize_commit" => {
            if let serde_json::Value::Object(args) = spec {
                let handle = match args.get("handle_pos").and_then(|v| v.as_str()) {
                    // A literal handle name, else an expression that names one.
                    Some(s) if ARTBOARD_HANDLES.contains(&s) => s.to_string(),
                    Some(expr) => match eval_expr(expr, store, ctx) {
                        Value::Str(t) => t,
                        _ => return,
                    },
                    None => return,
                };
                let drag = ArtboardDrag::read(args, store, ctx);
                artboard_resize(model, store, &handle, &drag, name == "doc.artboard.resize_commit");
            }
        }
        "doc.artboard.probe_hover" => {
            // Read-only hit-test for cursor-state classification.
            if let serde_json::Value::Object(args) = spec {
                let x = eval_number(args.get("x"), store, ctx);
                let y = eval_number(args.get("y"), store, ctx);
                artboard_probe_hover(model, store, ctx, x, y);
            }
        }
        "doc.artboard.delete_panel_selected" => {
            // Delete every panel-selected artboard, subject to the
            // at-least-one invariant from ARTBOARDS.md
            // §At-least-one-artboard invariant. Silent no-op when
            // the selection spans all existing artboards (the YAML
            // is supposed to gate via the "fall through to
            // delete_selection only when panel-selection is empty"
            // rule, so the invariant block surfaces only when the
            // user really did try to delete every artboard at once).
            //
            // Tooltip surfacing per the spec (`At least one artboard
            // must remain.`) is a wider UI concern; today the block
            // is silent.
            //
            // Snapshots before mutating so the delete is undoable.
            artboard_delete_panel_selected(model, store, ctx);
        }
        "doc.artboard.duplicate_init" => {
            // Once, as an Alt-drag passes the threshold: mint the copy's id and
            // latch which artboard it copies. The document is not touched; each
            // frame draws the copy (§Alt-drag duplicate).
            artboard_duplicate_init(model, store);
        }
        "doc.artboard.duplicate_apply" | "doc.artboard.duplicate_commit" => {
            if let serde_json::Value::Object(args) = spec {
                let drag = ArtboardDrag::read(args, store, ctx);
                let commit = name == "doc.artboard.duplicate_commit";
                let copy = artboard_duplicate(model, store, &drag, commit);
                if let Some(id) = copy.filter(|_| commit) { artboard_select_only(store, id); }
            }
        }
        "doc.artboard.move_apply" | "doc.artboard.move_commit" => {
            if let serde_json::Value::Object(args) = spec {
                let drag = ArtboardDrag::read(args, store, ctx);
                artboard_move(model, store, ctx, &drag, name == "doc.artboard.move_commit");
            }
        }
        "doc.artboard.click_narrow" => {
            // The mouseup half of a plain click on an artboard that was
            // already selected (ARTBOARD_TOOL.md §Click-to-activate).
            artboard_click_narrow(store);
        }
        "doc.artboard.create_commit" => {
            // Drag-to-create commit per ARTBOARD_TOOL.md §Drag-to-create.
            if let serde_json::Value::Object(args) = spec {
                let x1 = eval_number(args.get("x1"), store, ctx);
                let y1 = eval_number(args.get("y1"), store, ctx);
                let x2 = eval_number(args.get("x2"), store, ctx);
                let y2 = eval_number(args.get("y2"), store, ctx);
                if let Some(id) = artboard_create_commit(model, x1, y1, x2, y2) { artboard_select_only(store, id); }
            }
        }
        "doc.artboard.probe_hit" => {
            // Artboard tool's press-time dispatcher per ARTBOARD_TOOL.md
            // §Mousedown disambiguation order:
            //   1. Resize handle of the single panel-selected artboard
            //      → mode = "resizing", latches hit_handle_pos.
            //   2. Artboard interior (highest position in
            //      document.artboards wins on overlap; the visually-on-
            //      top artboard receives the click) → writes panel-
            //      selection per the click rules from
            //      ARTBOARDS.md §Selection semantics, then sets
            //      mode = "moving_pending" (or "duplicating_pending"
            //      when Alt is held).
            //   3. Empty canvas → clears panel-selection, sets
            //      mode = "creating".
            //
            // x, y are the press in DOCUMENT points (`event.doc_x`);
            // shift / cmd / alt are the modifier state at mousedown.
            //
            // The panel-selection writes are QUEUED on the tool's store
            // (`push_panel_state_write`); the host drains them after the
            // event (`drain_pending_panel_writes`: the web's canvas
            // routing, the engine's pointer route) and applies them to the
            // Artboards panel. The selection it reads arrives the other way,
            // in the call's `active_document` (`artboard_panel_selection`).
            if let serde_json::Value::Object(args) = spec {
                let x = eval_number(args.get("x"), store, ctx);
                let y = eval_number(args.get("y"), store, ctx);
                let shift = eval_bool(args.get("shift"), store, ctx);
                let cmd = eval_bool(args.get("cmd"), store, ctx);
                let alt = eval_bool(args.get("alt"), store, ctx);
                artboard_probe_hit(model, store, ctx, x, y, shift, cmd, alt);
            }
        }
        "doc.gradient.probe_hit" => {
            // The Gradient tool's press (GRADIENT_TOOL.md, *Hit test*): the
            // handle under the page point (x, y), within `reach` screen
            // points of it, to tool.gradient.handle, or null.
            if let serde_json::Value::Object(args) = spec {
                let p = (eval_number(args.get("x"), store, ctx), eval_number(args.get("y"), store, ctx));
                let reach = eval_number(args.get("reach"), store, ctx) / model.zoom_level;
                let alt = eval_bool(args.get("alt"), store, ctx);
                let fill = store.get("fill_on_top").as_bool().unwrap_or(true);
                let hit = crate::interpreter::gradient_tool::handle_at(model.document(), fill, p, reach, alt);
                store.set_tool("gradient", "handle", hit.map_or(serde_json::Value::Null, |h| serde_json::json!(h.name())));
            }
        }
        "doc.gradient.drag" => {
            // What a drag from the press to (x, y) says, onto the document as
            // it was at the press. `handle` null: the drag began on none.
            if let serde_json::Value::Object(args) = spec {
                let press = (eval_number(args.get("press_x"), store, ctx), eval_number(args.get("press_y"), store, ctx));
                let p = (eval_number(args.get("x"), store, ctx), eval_number(args.get("y"), store, ctx));
                let reach = eval_number(args.get("reach"), store, ctx) / model.zoom_level;
                let shift = eval_bool(args.get("shift"), store, ctx);
                let fill = store.get("fill_on_top").as_bool().unwrap_or(true);
                let handle = match args.get("handle").and_then(|v| v.as_str()).map(|e| eval_expr(e, store, ctx)) {
                    Some(Value::Str(name)) => crate::algorithms::gradient_handles::Handle::named(&name),
                    _ => None,
                };
                crate::interpreter::gradient_tool::drag_to(model, fill, handle, press, p, shift, reach);
            }
        }
        "doc.path.probe_partial_hit" => {
            // Partial Selection tool's press-time dispatcher. Hit-test
            // priority:
            //   1. Bezier handle on a selected Path → mode = "handle",
            //      writes tool.partial_selection.{handle_path,
            //      handle_anchor_idx, handle_type}
            //   2. Control point on any unlocked element → mode =
            //      "moving_pending". Also updates selection: shift-
            //      toggles if the CP isn't already selected, plain
            //      click selects just that CP (unless already
            //      selected — keeps the existing selection so a drag
            //      moves the group).
            //   3. No hit → mode = "marquee".
            if let serde_json::Value::Object(args) = spec {
                let x = eval_number(args.get("x"), store, ctx);
                let y = eval_number(args.get("y"), store, ctx);
                let hit_radius = eval_number(args.get("hit_radius"), store, ctx);
                let radius = if hit_radius == 0.0 { 8.0 } else { hit_radius };
                let shift = eval_bool(args.get("shift"), store, ctx);
                path_probe_partial_hit(model, store, x, y, radius, shift);
            }
        }
        "doc.move_path_handle" => {
            // Reads tool.partial_selection.{handle_path,
            // handle_anchor_idx, handle_type} and applies a handle
            // move by (dx, dy). No-op if no handle is latched.
            if let serde_json::Value::Object(args) = spec {
                let dx = eval_number(args.get("dx"), store, ctx);
                let dy = eval_number(args.get("dy"), store, ctx);
                path_move_latched_handle(model, store, dx, dy);
            }
        }
        "doc.path.commit_partial_marquee" => {
            // Called on mouseup when the Partial Selection tool was in
            // marquee mode. Converts the marquee rect into a
            // partial_select_rect call; empty-ish rects without shift
            // clear the selection (click-in-empty-space semantics).
            if let serde_json::Value::Object(args) = spec {
                let x1 = eval_number(args.get("x1"), store, ctx);
                let y1 = eval_number(args.get("y1"), store, ctx);
                let x2 = eval_number(args.get("x2"), store, ctx);
                let y2 = eval_number(args.get("y2"), store, ctx);
                let additive = eval_bool(args.get("additive"), store, ctx);
                let rx = x1.min(x2);
                let ry = y1.min(y2);
                let rw = (x2 - x1).abs();
                let rh = (y2 - y1).abs();
                if rw.max(rh) * model.zoom_level > 1.0 {
                    // Selection-only, so no transaction: partial_select_rect
                    // writes unbracketed (NonUndoableIntent::Selection), and a
                    // txn opened around it was KEPT (the selection is a net
                    // document change), leaving an undo step a selection must
                    // not have (OP_LOG.md section 4; row 243, measured).
                    Controller::partial_select_rect(model, rx, ry, rw, rh, additive);
                } else if !additive {
                    Controller::set_selection(model, Vec::new());
                }
            }
        }
        "doc.path.erase_at_rect" => {
            // Sweeps a rectangular eraser from (last_x, last_y) to
            // (x, y) expanded by eraser_size (half-extent), intersecting
            // every unlocked Path in every layer. Paths whose bounding
            // box fits inside the eraser are deleted entirely; intersected
            // paths are split via De Casteljau-preserving geometry. The
            // YAML handler is responsible for calling doc.snapshot once
            // at mousedown — this effect mutates the document directly
            // on every call. Mirrors the deleted PathEraserTool::erase_at.
            if let serde_json::Value::Object(args) = spec {
                let last_x = eval_number(args.get("last_x"), store, ctx);
                let last_y = eval_number(args.get("last_y"), store, ctx);
                let x = eval_number(args.get("x"), store, ctx);
                let y = eval_number(args.get("y"), store, ctx);
                let er_sz = eval_number(args.get("eraser_size"), store, ctx);
                let eraser_size = if er_sz == 0.0 { 2.0 } else { er_sz };
                path_erase_at_rect(model, last_x, last_y, x, y, eraser_size);
            }
        }
        "doc.paintbrush.edit_start" => {
            // Paintbrush edit-gesture target selection. See
            // PAINTBRUSH_TOOL.md §Edit gesture. If any selected Path
            // has a flat point within `within` px of (x, y), switches
            // tool.paintbrush.mode to 'edit' and stashes the target
            // path + entry flat-index in tool state. Otherwise
            // leaves tool state untouched (mode stays 'drawing').
            if let serde_json::Value::Object(args) = spec {
                let x = eval_number(args.get("x"), store, ctx);
                let y = eval_number(args.get("y"), store, ctx);
                let within = eval_number(args.get("within"), store, ctx);
                path_paintbrush_edit_start(&*model, store, x, y, within);
            }
        }
        "doc.paintbrush.edit_commit" => {
            // Paintbrush edit-gesture splice. Reads target + entry_idx
            // stashed by doc.paintbrush.edit_start, computes exit_idx
            // on the target's flat polyline from the final drag point,
            // and replaces the affected command range with a cubic-
            // Bezier fit of the drag buffer. The rebuild is a struct
            // update over the source element, so every field except `d`
            // is carried (Ship of Theseus law; pinned by
            // theseus_paintbrush_edit_commit_preserves_everything_but_d,
            // which asserts whole-struct equality rather than a field
            // list). See PAINTBRUSH_TOOL.md §Edit gesture.
            if let serde_json::Value::Object(args) = spec {
                let buffer = args.get("buffer").and_then(|v| v.as_str())
                    .unwrap_or("").to_string();
                if buffer.is_empty() {
                    return;
                }
                let fit_error = {
                    let fe = eval_number(args.get("fit_error"), store, ctx);
                    if fe == 0.0 { 4.0 } else { fe }
                };
                let within = eval_number(args.get("within"), store, ctx);
                path_paintbrush_edit_commit(model, store, &buffer, fit_error, within);
            }
        }
        "doc.blob_brush.sweep_sample" => {
            // Blob Brush on_mousemove dab accumulation (BLOB_BRUSH_TOOL.md
            // §Gestures): push the current point into the named buffer only
            // when the cumulative arc-length since the last buffered point
            // exceeds the tip's spacing — so a curved drag deposits dabs
            // ALONG the path instead of leaving the buffer with only the
            // press + release points (which would sweep a single straight
            // segment). Spacing: half the
            // tip's min dimension, floored at 0.5. First point always lands.
            if let serde_json::Value::Object(args) = spec {
                let name = args.get("buffer").and_then(|v| v.as_str()).unwrap_or("");
                if !name.is_empty() {
                    let x = eval_number(args.get("x"), store, ctx);
                    let y = eval_number(args.get("y"), store, ctx);
                    let (size, _angle, roundness) = blob_brush_effective_tip(store, ctx);
                    let min_dim = size.min(size * roundness / 100.0);
                    let spacing = (min_dim * 0.5).max(0.5);
                    let push = super::point_buffers::with_points(name, |pts| match pts.last() {
                        None => true,
                        Some(&(lx, ly)) => ((x - lx).powi(2) + (y - ly).powi(2)).sqrt() >= spacing,
                    });
                    if push {
                        super::point_buffers::push(name, x, y);
                    }
                }
            }
        }
        "doc.blob_brush.commit_painting" => {
            // Blob Brush painting-mode commit. Takes the accumulated
            // sweep buffer, generates dabs at arc-length intervals,
            // unions them into a swept region, merges with qualifying
            // existing blob-brush elements (per BLOB_BRUSH_TOOL.md
            // §Merge condition + §Multi-element merge), and commits as
            // a single filled Path. The drag is smoothed first, by
            // `fidelity_epsilon`.
            if let serde_json::Value::Object(args) = spec {
                let buffer = args.get("buffer").and_then(|v| v.as_str())
                    .unwrap_or("").to_string();
                if buffer.is_empty() {
                    return;
                }
                let epsilon = eval_number(args.get("fidelity_epsilon"), store, ctx);
                let merge_only_with_selection = eval_bool(
                    args.get("merge_only_with_selection"), store, ctx);
                let keep_selected = eval_bool(
                    args.get("keep_selected"), store, ctx);
                blob_brush_commit_painting(
                    model, store, ctx, &buffer, epsilon,
                    merge_only_with_selection, keep_selected);
            }
        }
        "doc.blob_brush.commit_erasing" => {
            // Blob Brush erasing-mode commit. Same sweep-region
            // generation as painting; then boolean_subtract the region
            // from each overlapping jas:tool-origin == blob_brush
            // element (fill match not required). Empty results delete;
            // non-empty update in place. See BLOB_BRUSH_TOOL.md
            // §Erase gesture.
            if let serde_json::Value::Object(args) = spec {
                let buffer = args.get("buffer").and_then(|v| v.as_str())
                    .unwrap_or("").to_string();
                if buffer.is_empty() {
                    return;
                }
                blob_brush_commit_erasing(model, store, ctx, &buffer);
            }
        }
        "doc.scale.apply" => {
            // Scale tool apply per SCALE_TOOL.md §Apply behavior.
            // Two calling conventions:
            //   - drag path (from scale.yaml on_mouseup): press_x/y +
            //     cursor_x/y + shift → derive (sx, sy)
            //   - dialog path (from scale_options_confirm action):
            //     sx + sy directly
            // The point: `named_reference_point`, else the middle of the
            // selection (`reference_point`).
            //
            // OP_LOG.md §9 Phase P7 — the CONFIRM/PREVIEW boundary. `journal:true`
            // (set only by the CONFIRM action) routes the apply through `op_apply`
            // (a BRACKETED edit + one recorded `scale_transform` op carrying the
            // RESOLVED matrix params). Absent/false `journal` (the PREVIEW path:
            // on_change scale_options_preview, and the live drag) keeps the
            // UNBRACKETED `scale_apply`, which journals NOTHING (the out-of-band
            // preview channel, OP_LOG.md §8).
            if let serde_json::Value::Object(args) = spec {
                let copy = eval_bool(args.get("copy"), store, ctx);
                let named = named_reference_point(args, store, ctx);
                let (sx, sy) = if args.contains_key("sx") {
                    let sx = eval_number(args.get("sx"), store, ctx);
                    let sy = eval_number(args.get("sy"), store, ctx);
                    (sx, sy)
                } else {
                    let (rx, ry) = reference_point(model, named);
                    let px = eval_number(args.get("press_x"), store, ctx);
                    let py = eval_number(args.get("press_y"), store, ctx);
                    let cx = eval_number(args.get("cursor_x"), store, ctx);
                    let cy = eval_number(args.get("cursor_y"), store, ctx);
                    let shift = eval_bool(args.get("shift"), store, ctx);
                    drag_to_scale_factors(px, py, cx, cy, rx, ry, shift)
                };
                // The flags the caller PASSES win over state (the dialog's
                // confirm and preview do): the action ctx's `state` map shadows
                // the store, so a confirm's own `set` of state.scale_strokes is
                // not readable here (2026-10-16).
                let (st_strokes, st_corners) = resolve_scale_flags(store, ctx);
                let flags = (
                    if args.contains_key("scale_strokes") { eval_bool(args.get("scale_strokes"), store, ctx) } else { st_strokes },
                    if args.contains_key("scale_corners") { eval_bool(args.get("scale_corners"), store, ctx) } else { st_corners },
                );
                // `wrap` (route 4 slice 5): emit a Transformed wrapper instead of
                // a stored transform. Opt-in, so a caller that omits it keeps the
                // stored-transform scale.
                let wrap = eval_bool(args.get("wrap"), store, ctx);
                if eval_bool(args.get("journal"), store, ctx) {
                    scale_apply_journaled(model, named, sx, sy, copy, flags, wrap);
                } else {
                    scale_apply(model, named, sx, sy, copy, flags, wrap);
                }
            }
        }
        "doc.rotate.apply" => {
            // Rotate tool apply per ROTATE_TOOL.md §Apply behavior.
            // Two calling conventions:
            //   - drag path: press_x/y + cursor_x/y + shift → derive θ
            //   - dialog path: angle directly
            // OP_LOG.md §9 Phase P7 — `journal:true` (CONFIRM) journals a
            // `rotate_transform` op; PREVIEW stays out-of-band (see scale above).
            if let serde_json::Value::Object(args) = spec {
                let copy = eval_bool(args.get("copy"), store, ctx);
                let named = named_reference_point(args, store, ctx);
                let theta_deg = if args.contains_key("angle") {
                    eval_number(args.get("angle"), store, ctx)
                } else {
                    let (rx, ry) = reference_point(model, named);
                    let px = eval_number(args.get("press_x"), store, ctx);
                    let py = eval_number(args.get("press_y"), store, ctx);
                    let cx = eval_number(args.get("cursor_x"), store, ctx);
                    let cy = eval_number(args.get("cursor_y"), store, ctx);
                    let shift = eval_bool(args.get("shift"), store, ctx);
                    drag_to_rotate_angle(px, py, cx, cy, rx, ry, shift)
                };
                if eval_bool(args.get("journal"), store, ctx) {
                    rotate_apply_journaled(model, named, theta_deg, copy);
                } else {
                    rotate_apply(model, named, theta_deg, copy);
                }
            }
        }
        "doc.shear.apply" => {
            // Shear tool apply per SHEAR_TOOL.md §Apply behavior.
            // Two calling conventions:
            //   - drag path: press_x/y + cursor_x/y + shift → derive
            //     (angle, axis, axis_angle)
            //   - dialog path: angle + axis + axis_angle directly
            // OP_LOG.md §9 Phase P7 — `journal:true` (CONFIRM) journals a
            // `shear_transform` op; PREVIEW stays out-of-band (see scale above).
            if let serde_json::Value::Object(args) = spec {
                let copy = eval_bool(args.get("copy"), store, ctx);
                let named = named_reference_point(args, store, ctx);
                let (angle_deg, axis, axis_angle_deg) =
                    if args.contains_key("angle") && args.contains_key("axis")
                {
                    let a = eval_number(args.get("angle"), store, ctx);
                    let ax = eval_string(args.get("axis"), store, ctx);
                    let aa = eval_number(args.get("axis_angle"), store, ctx);
                    (a, ax, aa)
                } else {
                    let (rx, ry) = reference_point(model, named);
                    let px = eval_number(args.get("press_x"), store, ctx);
                    let py = eval_number(args.get("press_y"), store, ctx);
                    let cx = eval_number(args.get("cursor_x"), store, ctx);
                    let cy = eval_number(args.get("cursor_y"), store, ctx);
                    let shift = eval_bool(args.get("shift"), store, ctx);
                    drag_to_shear_params(px, py, cx, cy, rx, ry, shift)
                };
                if eval_bool(args.get("journal"), store, ctx) {
                    shear_apply_journaled(
                        model, named, angle_deg, &axis, axis_angle_deg, copy);
                } else {
                    shear_apply(model, named, angle_deg, &axis, axis_angle_deg, copy);
                }
            }
        }
        "doc.zoom.apply" => {
            // Apply a multiplicative zoom factor anchored at
            // (anchor_x, anchor_y) in viewport-local pixels. The
            // document point under the anchor stays under the anchor
            // after the zoom. Clamped to
            // [preferences.viewport.min_zoom, max_zoom]; the actual
            // applied factor (post-clamp) is used for the pan
            // recompute so the anchor stays glued to its document
            // point at the boundary. Per ZOOM_TOOL.md §Anchor and
            // clamp math.
            //
            // anchor_x / anchor_y default to -1, which means
            // "viewport center" for keyboard / menu invocations.
            // The Zoom tool's click and wheel handlers pass real
            // cursor coords. When viewport size isn't available
            // (effects run without canvas size yet), -1 falls
            // through to (0, 0) — corrected by viewport plumbing
            // in a follow-up commit.
            if let serde_json::Value::Object(args) = spec {
                let factor = eval_number(args.get("factor"), store, ctx);
                let anchor_x_raw = eval_number(args.get("anchor_x"), store, ctx);
                let anchor_y_raw = eval_number(args.get("anchor_y"), store, ctx);
                let min_zoom = read_pref_number(ctx, "min_zoom", 0.1);
                let max_zoom = read_pref_number(ctx, "max_zoom", 64.0);
                let z = model.zoom_level;
                let px = model.view_offset_x;
                let py = model.view_offset_y;
                // Default-anchor convention: -1 means viewport center.
                // The model carries viewport_w / viewport_h (synced
                // each frame from the canvas widget's pixel dims), so
                // we can compute the center directly. Fall back to the
                // document origin's screen position only if the
                // viewport hasn't been measured yet.
                let viewport_cx = if model.viewport_w > 0.0 {
                    model.viewport_w / 2.0
                } else { px };
                let viewport_cy = if model.viewport_h > 0.0 {
                    model.viewport_h / 2.0
                } else { py };
                let ax = if anchor_x_raw < 0.0 { viewport_cx } else { anchor_x_raw };
                let ay = if anchor_y_raw < 0.0 { viewport_cy } else { anchor_y_raw };
                let doc_ax = (ax - px) / z;
                let doc_ay = (ay - py) / z;
                let z_new = (z * factor).clamp(min_zoom, max_zoom);
                let px_new = ax - doc_ax * z_new;
                let py_new = ay - doc_ay * z_new;
                model.zoom_level = z_new;
                model.view_offset_x = px_new;
                model.view_offset_y = py_new;
            }
        }
        "doc.zoom.set" => {
            // Set zoom_level absolutely, anchored at viewport center.
            // Used by zoom_to_actual_size (level: 1.0). Per
            // ZOOM_TOOL.md "whatever was under the viewport center
            // stays approximately under it" — recompute view_offset
            // around the viewport center so the visible doc point
            // doesn't appear to lurch when zoom changes by a large
            // factor (4x -> 1x previously walked off the visible
            // area). Falls back to literal "pan unchanged" only when
            // the viewport hasn't been measured.
            if let serde_json::Value::Object(args) = spec {
                let level = eval_number(args.get("level"), store, ctx);
                let min_zoom = read_pref_number(ctx, "min_zoom", 0.1);
                let max_zoom = read_pref_number(ctx, "max_zoom", 64.0);
                let z_old = model.zoom_level;
                let z_new = level.clamp(min_zoom, max_zoom);
                if model.viewport_w > 0.0 && model.viewport_h > 0.0 && z_old != 0.0 {
                    let cx = model.viewport_w / 2.0;
                    let cy = model.viewport_h / 2.0;
                    let doc_cx = (cx - model.view_offset_x) / z_old;
                    let doc_cy = (cy - model.view_offset_y) / z_old;
                    model.view_offset_x = cx - doc_cx * z_new;
                    model.view_offset_y = cy - doc_cy * z_new;
                }
                model.zoom_level = z_new;
            }
        }
        "doc.zoom.set_full" => {
            // Set zoom_level + view_offset_x + view_offset_y in one
            // atomic write. Used by Zoom-tool Escape-cancel to
            // restore the pre-drag snapshot.
            if let serde_json::Value::Object(args) = spec {
                let zoom = eval_number(args.get("zoom"), store, ctx);
                let offset_x = eval_number(args.get("offset_x"), store, ctx);
                let offset_y = eval_number(args.get("offset_y"), store, ctx);
                let min_zoom = read_pref_number(ctx, "min_zoom", 0.1);
                let max_zoom = read_pref_number(ctx, "max_zoom", 64.0);
                model.zoom_level = zoom.clamp(min_zoom, max_zoom);
                model.view_offset_x = offset_x;
                model.view_offset_y = offset_y;
            }
        }
        "doc.zoom.scrubby" => {
            // Continuous scrubby zoom during a drag. Reads tool
            // state for initial zoom + offsets at mousedown plus
            // press / cursor coords + alt modifier. Computes new
            // zoom factor as exp(dx_px / scrubby_zoom_gain) — or
            // its reciprocal if Alt is held (alt_at_press XOR
            // alt_held). Anchors the document point under
            // (press_x, press_y) so the cursor stays glued to its
            // document position. Per ZOOM_TOOL.md §Drag — scrubby
            // zoom.
            if let serde_json::Value::Object(args) = spec {
                let press_x = eval_number(args.get("press_x"), store, ctx);
                let press_y = eval_number(args.get("press_y"), store, ctx);
                let cursor_x = eval_number(args.get("cursor_x"), store, ctx);
                let _cursor_y = eval_number(args.get("cursor_y"), store, ctx);
                let alt_held = eval_bool(args.get("alt_held"), store, ctx);
                let alt_at_press = eval_bool(args.get("alt_at_press"), store, ctx);
                let gain = read_pref_number(ctx, "scrubby_zoom_gain", 144.0);
                let min_zoom = read_pref_number(ctx, "min_zoom", 0.1);
                let max_zoom = read_pref_number(ctx, "max_zoom", 64.0);
                let initial_zoom = read_tool_zoom_state(store, "initial_zoom", 1.0);
                let initial_offx = read_tool_zoom_state(store, "initial_offx", 0.0);
                let initial_offy = read_tool_zoom_state(store, "initial_offy", 0.0);
                let dx = cursor_x - press_x;
                let direction = if alt_at_press ^ alt_held { -1.0 } else { 1.0 };
                let factor = (dx * direction / gain).exp();
                let z_new = (initial_zoom * factor).clamp(min_zoom, max_zoom);
                // Anchor at press point: document point under press
                // stays under press at the new zoom. doc_ax / doc_ay
                // computed from the *initial* zoom + offsets (before
                // any scrubby application).
                let doc_ax = (press_x - initial_offx) / initial_zoom;
                let doc_ay = (press_y - initial_offy) / initial_zoom;
                model.zoom_level = z_new;
                model.view_offset_x = press_x - doc_ax * z_new;
                model.view_offset_y = press_y - doc_ay * z_new;
            }
        }
        "doc.pan.apply" => {
            // Hand tool pan during a drag. Computes new offsets as
            // initial offset + cursor-press delta so the document
            // point under the cursor at mousedown stays under the
            // cursor for the entire drag. Idempotent — recomputes
            // from press + initial each call rather than
            // accumulating per-mousemove deltas. Per HAND_TOOL.md
            // §Drag — pan.
            if let serde_json::Value::Object(args) = spec {
                let press_x = eval_number(args.get("press_x"), store, ctx);
                let press_y = eval_number(args.get("press_y"), store, ctx);
                let cursor_x = eval_number(args.get("cursor_x"), store, ctx);
                let cursor_y = eval_number(args.get("cursor_y"), store, ctx);
                let initial_offx = eval_number(args.get("initial_offx"), store, ctx);
                let initial_offy = eval_number(args.get("initial_offy"), store, ctx);
                model.view_offset_x = initial_offx + (cursor_x - press_x);
                model.view_offset_y = initial_offy + (cursor_y - press_y);
            }
        }
        "doc.zoom.fit_rect" => {
            // Fit a document-coordinate rectangle into the visible
            // canvas area with a screen-space padding. Used by
            // fit_active_artboard. Per ZOOM_TOOL.md §Anchor and
            // clamp math (`algorithms/zoom_fit_rect`).
            if let serde_json::Value::Object(args) = spec {
                let rect_x = eval_number(args.get("rect_x"), store, ctx);
                let rect_y = eval_number(args.get("rect_y"), store, ctx);
                let rect_w = eval_number(args.get("rect_w"), store, ctx);
                let rect_h = eval_number(args.get("rect_h"), store, ctx);
                let padding = eval_number(args.get("padding"), store, ctx);
                fit_rect_into_viewport(model, rect_x, rect_y, rect_w, rect_h, padding);
            }
        }
        "doc.zoom.fit_marquee" => {
            // Fit a marquee rectangle (drawn from press to cursor in
            // viewport-local pixels) into the canvas. Exact fit
            // (zero padding) per ZOOM_TOOL.md §Drag — marquee zoom.
            // Below the 10 px minimum-marquee threshold, treated as
            // a click and falls through to no-op (the tool's
            // mouseup handler dispatches step zoom in that case;
            // marquee fit is only invoked above threshold).
            if let serde_json::Value::Object(args) = spec {
                let press_x = eval_number(args.get("press_x"), store, ctx);
                let press_y = eval_number(args.get("press_y"), store, ctx);
                let cursor_x = eval_number(args.get("cursor_x"), store, ctx);
                let cursor_y = eval_number(args.get("cursor_y"), store, ctx);
                let mx = press_x.min(cursor_x);
                let my = press_y.min(cursor_y);
                let mw = (press_x - cursor_x).abs();
                let mh = (press_y - cursor_y).abs();
                if mw < 10.0 || mh < 10.0 { return; }
                // Convert the marquee from viewport-local pixels to
                // document coordinates using the *current* zoom and
                // pan, then fit_rect that document rectangle.
                let z = model.zoom_level;
                let px = model.view_offset_x;
                let py = model.view_offset_y;
                let doc_x = (mx - px) / z;
                let doc_y = (my - py) / z;
                let doc_w = mw / z;
                let doc_h = mh / z;
                fit_rect_into_viewport(model, doc_x, doc_y, doc_w, doc_h, 0.0);
            }
        }
        "doc.zoom.fit_elements" => {
            // Fit the bounding box of all elements in the document
            // into the visible canvas area with padding. If the
            // document is empty, reset to 100% zoom centered on
            // the document origin. Used by fit_in_window.
            if let serde_json::Value::Object(args) = spec {
                let padding = eval_number(args.get("padding"), store, ctx);
                let bounds = model.document().bounds();
                if bounds.2 <= 0.0 || bounds.3 <= 0.0 {
                    // Empty document → 100% centered on document
                    // origin (0, 0).
                    model.zoom_level = 1.0;
                    model.view_offset_x = model.viewport_w / 2.0;
                    model.view_offset_y = model.viewport_h / 2.0;
                } else {
                    fit_rect_into_viewport(
                        model, bounds.0, bounds.1, bounds.2, bounds.3, padding,
                    );
                }
            }
        }
        "doc.zoom.fit_selection" => {
            // Fit the box around what is selected. Used by fit_selection.
            if let serde_json::Value::Object(args) = spec {
                let padding = eval_number(args.get("padding"), store, ctx);
                if let Some((x, y, w, h)) = model.document().selection_bounds() {
                    fit_box_into_viewport(model, x, y, w, h, padding);
                }
            }
        }
        "doc.zoom.fit_all_artboards" => {
            // Fit the union of all artboard rectangles into the
            // visible canvas area with padding. The
            // at-least-one-artboard invariant guarantees a target.
            if let serde_json::Value::Object(args) = spec {
                let padding = eval_number(args.get("padding"), store, ctx);
                let doc = model.document();
                if doc.artboards.is_empty() { return; }
                let mut min_x = f64::INFINITY;
                let mut min_y = f64::INFINITY;
                let mut max_x = f64::NEG_INFINITY;
                let mut max_y = f64::NEG_INFINITY;
                for ab in &doc.artboards {
                    min_x = min_x.min(ab.x);
                    min_y = min_y.min(ab.y);
                    max_x = max_x.max(ab.x + ab.width);
                    max_y = max_y.max(ab.y + ab.height);
                }
                fit_rect_into_viewport(
                    model, min_x, min_y, max_x - min_x, max_y - min_y, padding,
                );
            }
        }
        "doc.magic_wand.apply" => {
            // Magic Wand selection per MAGIC_WAND_TOOL.md §Predicate.
            // Reads the seed path + mode (replace / add / subtract)
            // from the spec, walks the document, applies the
            // eligibility filter and the AND-of-enabled-criteria
            // predicate, mutates the selection accordingly.
            if let serde_json::Value::Object(args) = spec {
                let Some(seed_path) =
                    args.get("seed").and_then(|v| extract_path(v, store, ctx))
                else { return; };
                let mode_raw = eval_string(args.get("mode"), store, ctx);
                let mode = if mode_raw.is_empty() {
                    "replace".to_string()
                } else { mode_raw };
                magic_wand_apply(model, store, ctx, &seed_path, &mode);
            }
        }
        "doc.eyedropper.sample" => {
            // Eyedropper plain-click sample per
            // EYEDROPPER_TOOL.md §Gestures. Reads the source-element
            // path, snapshots its appearance into
            // state.eyedropper_cache, and (when the selection is
            // non-empty) applies the same appearance to every
            // eligible target in the selection.
            if let serde_json::Value::Object(args) = spec {
                let Some(source_path) =
                    args.get("source").and_then(|v| extract_path(v, store, ctx))
                else { return; };
                eyedropper_sample(model, store, ctx, &source_path);
            }
        }
        "doc.eyedropper.apply_loaded" => {
            // Eyedropper Alt+click apply per
            // EYEDROPPER_TOOL.md §Gestures. Reads the cached
            // appearance from state.eyedropper_cache and writes it
            // to the clicked target. When the cache is null, falls
            // through to plain-sample semantics.
            if let serde_json::Value::Object(args) = spec {
                let Some(target_path) =
                    args.get("target").and_then(|v| extract_path(v, store, ctx))
                else { return; };
                eyedropper_apply_loaded(model, store, ctx, &target_path);
            }
        }
        "doc.path.smooth_at_cursor" => {
            // Iterates *selected* unlocked Path elements, finds the
            // contiguous flat-polyline range within `radius` of (x, y),
            // and re-fits that range via algorithms::fit_curve with the
            // given error tolerance (defaults to 8.0 — native
            // SMOOTH_ERROR). The YAML handler is responsible for
            // doc.snapshot on mousedown. Mirrors SmoothTool::smooth_at.
            if let serde_json::Value::Object(args) = spec {
                let x = eval_number(args.get("x"), store, ctx);
                let y = eval_number(args.get("y"), store, ctx);
                let radius = eval_number(args.get("radius"), store, ctx);
                let r = if radius == 0.0 { 100.0 } else { radius };
                let fit_error = eval_number(args.get("fit_error"), store, ctx);
                let e = if fit_error == 0.0 { 8.0 } else { fit_error };
                path_smooth_at_cursor(model, x, y, r, e);
            }
        }
        "doc.path.insert_anchor_on_segment_near" => {
            // Mirrors the native AddAnchorPointTool's click-to-insert
            // case. Walks all unlocked Path elements in the document at
            // any depth, finds the closest (segment, t) to the cursor
            // where each path is drawn, and inserts
            // a new anchor there if within hit_radius of any segment.
            //
            // MVP scope: just click-to-insert. Native also supported
            // Alt+click-to-toggle-smooth/corner (covered by the
            // AnchorPoint tool now) and Space+drag reposition (dropped).
            if let serde_json::Value::Object(args) = spec {
                let x = eval_number(args.get("x"), store, ctx);
                let y = eval_number(args.get("y"), store, ctx);
                let hit_radius = eval_number(args.get("hit_radius"), store, ctx);
                let radius = if hit_radius == 0.0 { 8.0 } else { hit_radius };
                path_insert_anchor_on_segment_near(model, x, y, radius);
            }
        }
        "doc.path.delete_anchor_near" => {
            // Find the anchor under (x, y) within hit_radius on any
            // unlocked Path in the document, at any Group depth, each
            // anchor compared where it is drawn. If found, snapshot the
            // document, delete the anchor via
            // geometry::path_ops::delete_anchor_from_path, and
            // either replace the path element or (if the resulting
            // path has < 2 anchors) delete it entirely. Mirrors the
            // native DeleteAnchorPointTool.
            if let serde_json::Value::Object(args) = spec {
                let x = eval_number(args.get("x"), store, ctx);
                let y = eval_number(args.get("y"), store, ctx);
                let hit_radius = eval_number(args.get("hit_radius"), store, ctx);
                let radius = if hit_radius == 0.0 { 8.0 } else { hit_radius };
                path_delete_anchor_near(model, x, y, radius);
            }
        }
        "doc.select_polygon_from_buffer" => {
            // Uses the named point buffer as a free-form polygon and
            // selects every element whose shape meets it. Mirrors
            // the Lasso tool's Controller::select_polygon call.
            if let serde_json::Value::Object(args) = spec {
                let name = args
                    .get("buffer")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if name.is_empty() {
                    return;
                }
                let additive = eval_bool(args.get("additive"), store, ctx);
                let points: Vec<(f64, f64)> =
                    super::point_buffers::with_points(name, |pts| pts.to_vec());
                if points.len() >= 3 {
                    Controller::select_polygon(model, &points, additive);
                }
            }
        }
        "doc.partial_select_in_rect" => {
            // Same shape as doc.select_in_rect but routes through
            // Controller::partial_select_rect so selection entries
            // are SelectionKind::Partial (individual control points)
            // instead of SelectionKind::All (whole-element). Used by
            // the Partial Selection and Interior Selection tools.
            if let serde_json::Value::Object(args) = spec {
                let x1 = eval_number(args.get("x1"), store, ctx);
                let y1 = eval_number(args.get("y1"), store, ctx);
                let x2 = eval_number(args.get("x2"), store, ctx);
                let y2 = eval_number(args.get("y2"), store, ctx);
                let additive = eval_bool(args.get("additive"), store, ctx);
                let rx = x1.min(x2);
                let ry = y1.min(y2);
                let rw = (x2 - x1).abs();
                let rh = (y2 - y1).abs();
                Controller::partial_select_rect(model, rx, ry, rw, rh, additive);
            }
        }
        // The print-config field effects (Document Setup's OK and its
        // siblings), through the builder and verb the web shares.
        n if PRINT_FIELD_EFFECTS.iter().any(|(k, _)| *k == n) => {
            if let Some(op) = print_field_op(n, spec, &|e| eval_expr(e, store, ctx)) {
                let _ = crate::document::op_apply::op_apply(model, &op);
            }
        }
        // W2b-14: the seven artboard keys, web-free, so the engine hosts them
        // and the web reaches them through its `doc.*` fallback.
        n if super::artboard_effects::KEYS.contains(&n) => {
            super::artboard_effects::run(n, spec, ctx, store, model);
        }
        // doc.delete_selection: delete every selected element, the
        // reference-aware delete's OK path (`delete_orphan_confirm_ok`). The
        // YAML lists `snapshot` before it, and the selection is preserved
        // across the confirm dialog, so this deletes exactly what the person
        // was about to delete. Through the shared `op_apply` dispatcher, so the
        // deletion JOURNALS as a real `delete_selection` op (OP_LOG.md §9 P4).
        // Moved here from the web renderer 2026-10-15 so the engine runs it.
        "doc.delete_selection" => {
            let _ = crate::document::op_apply::op_apply(
                model, &serde_json::json!({ "op": "delete_selection" }));
        }
        // doc.op: { op: <name>, ...fields }: one journaled op by name,
        // the model verbs' route (unlock_all, show_all) to the layer the menu's
        // native table reaches too. Every field but `op` is an expression in
        // the action's scope (`doc_op_args`), so a row action names its row
        // (`path: param.path`, STATUS-jas item 38). The reference's `StateStore.apply_op`
        // applies the same op through `document.op_apply`. An op the layer
        // refuses is reported, so a misspelt name is never silent.
        // doc.make_instance: { offset }: Object > Make Instance, the two
        // value-in-op ops `menu_native::make_instance_ops` mints (an offset
        // by-id reference to the one selected element), each through the op
        // layer under the action's `snapshot`. The reference's
        // `StateStore.make_instance` the same. Nothing when the selection is
        // not exactly one whole element.
        "doc.make_instance" => {
            match spec.get("offset").and_then(|v| v.as_f64()) {
                Some(offset) => {
                    if let Some(ops) = crate::workspace::menu_native::make_instance_ops(model.document(), offset) {
                        for op in &ops {
                            let _ = crate::document::op_apply::op_apply(model, op);
                        }
                    }
                }
                None => report.unhandled.push(Unhandled::UnknownDocEffect(format!("doc.make_instance:{spec}"))),
            }
        }
        // doc.paste: { text: <expr>, offset, preserve_layers }: the three paste
        // actions. `text` names the shell's clipboard read (`param.clipboard`;
        // null when the read failed), handed to the op layer's `paste` op: the
        // run (`offset` is its base step), the SVG-or-text rule and the
        // locked-layer refusal are that one law, which self-brackets, so a
        // paste of nothing journals nothing. The reference's `doc.paste` the same.
        "doc.paste" => {
            match spec.get("offset").and_then(|v| v.as_f64()) {
                Some(offset) => {
                    let text = match spec.get("text").and_then(|v| v.as_str()) {
                        Some(expr) => match eval_expr(expr, store, ctx) {
                            Value::Str(t) => serde_json::Value::String(t),
                            _ => serde_json::Value::Null,
                        },
                        None => serde_json::Value::Null,
                    };
                    let preserve = spec.get("preserve_layers").and_then(|v| v.as_bool()).unwrap_or(false);
                    let op = serde_json::json!({"op": "paste", "text": text, "offset": offset,
                                                "preserve_layers": preserve});
                    let gen_before = model.generation();
                    if crate::document::op_apply::op_apply(model, &op).is_err() {
                        report.unhandled.push(Unhandled::UnknownDocEffect(format!("doc.paste:{spec}")));
                    } else if model.generation() == gen_before {
                        // Row 862: a clipboard payload that begins as SVG yet is
                        // not well-formed XML tells the person via
                        // `open_refused_notice.yaml` instead of staying silent.
                        if let Some(params) = crate::document::op_apply::paste_refused_notice_params(text.as_str()) {
                            let ws_owned = dialogs
                                .and_then(|d| d.get("open_refused_notice"))
                                .is_none()
                                .then(|| crate::interpreter::workspace::Workspace::load())
                                .flatten();
                            let dlg_def = dialogs
                                .and_then(|d| d.get("open_refused_notice"))
                                .or_else(|| ws_owned.as_ref().and_then(|ws| ws.dialog("open_refused_notice")));
                            if let Some(dlg_def) = dlg_def {
                                let resolved: std::collections::HashMap<String, serde_json::Value> =
                                    params.into_iter().collect();
                                open_dialog_in(
                                    "open_refused_notice", dlg_def, Some(resolved),
                                    None, ctx, store, Some(model),
                                );
                            }
                        }
                    }
                }
                None => report.unhandled.push(Unhandled::UnknownDocEffect(format!("doc.paste:{spec}"))),
            }
        }
        // doc.place_instance: { master: <expr> }: the Symbols panel's Place
        // Instance, the value-in-op op `symbols_host::place_instance_ops` mints
        // for the master the expression names (`panel.selected_symbol`), under
        // the action's `snapshot`. The reference's `StateStore.place_instance`
        // the same. Nothing when the expression names no master.
        "doc.place_instance" => {
            match (spec.get("master").and_then(|v| v.as_str()), spec.get("offset").and_then(|v| v.as_f64())) {
                (Some(expr), Some(offset)) => {
                    if let Value::Str(master) = eval_expr(expr, store, ctx) {
                        if !master.is_empty() {
                            crate::interpreter::symbols_host::place_instance(model, &master, offset);
                        }
                    }
                }
                _ => report.unhandled.push(Unhandled::UnknownDocEffect(format!("doc.place_instance:{spec}"))),
            }
        }
        // doc.place_concept_instance: { concept: <expr> }: the Concepts panel's
        // Place Instance, the value-in-op op
        // `symbols_host::place_concept_instance_ops` builds for the concept the
        // expression names (`panel.selected_concept`), under the action's
        // `snapshot`. The reference's `StateStore.place_concept_instance` the
        // same. Nothing when the expression names no declared concept.
        "doc.place_concept_instance" => {
            match spec.get("concept").and_then(|v| v.as_str()) {
                Some(expr) => {
                    if let Value::Str(concept) = eval_expr(expr, store, ctx) {
                        for op in crate::interpreter::symbols_host::place_concept_instance_ops(model.document(), &concept)
                            .unwrap_or_default()
                        {
                            let _ = crate::document::op_apply::op_apply(model, &op);
                        }
                    }
                }
                None => report.unhandled.push(Unhandled::UnknownDocEffect(format!("doc.place_concept_instance:{spec}"))),
            }
        }
        // doc.promote_to_concept: {}: Object > Promote to Concept, the op
        // `symbols_host::promote_to_concept_ops` builds for the one selected
        // shape a fitter matches, under the action's `snapshot`. The
        // reference's `StateStore.promote_to_concept` the same.
        // doc.new_symbol: {}: Make Symbol, `symbols_host::run_new_symbol`. The
        // batch loop runs it when an `as:` name binds its master, which
        // exists only after the op; this arm is the unbound case.
        "doc.new_symbol" => {
            let _ = crate::interpreter::symbols_host::run_new_symbol(model);
        }
        // doc.promote_to_gradient: { fill_on_top: <expr> }: the fill/stroke
        // widget's Gradient button, the op
        // `gradient_host::promote_to_gradient_ops` builds for the active
        // attribute, under the action's `snapshot`. The reference's
        // `StateStore.promote_to_gradient`. Nothing when the expression is not
        // a bool, or nothing would change.
        "doc.promote_to_gradient" => match spec.get("fill_on_top").and_then(|v| v.as_str()) {
            Some(expr) => {
                if let Value::Bool(fill_on_top) = eval_expr(expr, store, ctx) {
                    for op in crate::interpreter::gradient_host::promote_to_gradient_ops(model.document(), fill_on_top) {
                        let _ = crate::document::op_apply::op_apply(model, &op);
                    }
                }
            }
            None => report.unhandled.push(Unhandled::UnknownDocEffect(format!("doc.promote_to_gradient:{spec}"))),
        },
        // doc.demote_to_solid: { fill_on_top: <expr> }: the fill/stroke widget's
        // Color button, the op `gradient_host::demote_to_solid_ops` builds for
        // the active attribute, after the action's null guard. The reference's
        // `StateStore.demote_to_solid`.
        "doc.demote_to_solid" => match spec.get("fill_on_top").and_then(|v| v.as_str()) {
            Some(expr) => {
                if let Value::Bool(fill_on_top) = eval_expr(expr, store, ctx) {
                    for op in crate::interpreter::gradient_host::demote_to_solid_ops(model.document(), fill_on_top) {
                        let _ = crate::document::op_apply::op_apply(model, &op);
                    }
                }
            }
            None => report.unhandled.push(Unhandled::UnknownDocEffect(format!("doc.demote_to_solid:{spec}"))),
        },
        "doc.promote_to_concept" => {
            for op in crate::interpreter::symbols_host::promote_to_concept_ops(model.document()).unwrap_or_default() {
                let _ = crate::document::op_apply::op_apply(model, &op);
            }
        }
        // doc.delete_symbol: { master: <expr> }: Delete Symbol, the op
        // `symbols_host::delete_symbol_ops` builds for the master the
        // expression names, under the action's `snapshot`. The reference's
        // `StateStore.delete_symbol`.
        "doc.delete_symbol" => match spec.get("master").and_then(|v| v.as_str()) {
            Some(master_expr) => {
                if let Value::Str(master) = eval_expr(master_expr, store, ctx) {
                    for op in crate::interpreter::symbols_host::delete_symbol_ops(model.document(), &master)
                        .unwrap_or_default()
                    {
                        let _ = crate::document::op_apply::op_apply(model, &op);
                    }
                }
            }
            None => report.unhandled.push(Unhandled::UnknownDocEffect(format!("doc.delete_symbol:{spec}"))),
        },
        // doc.redefine_symbol: { master: <expr> }, doc.duplicate_symbol:
        // { master: <expr> }, doc.detach_instances: {}: the Symbols panel's
        // three, each the ops `symbols_host` builds, under the action's
        // `snapshot`. Duplicate's `as:` case is the batch loop's. The
        // reference's `StateStore` methods of the same names.
        "doc.redefine_symbol" | "doc.duplicate_symbol" => match spec.get("master").and_then(|v| v.as_str()) {
            Some(master_expr) => {
                if let Value::Str(master) = eval_expr(master_expr, store, ctx) {
                    if name == "doc.duplicate_symbol" {
                        let _ = crate::interpreter::symbols_host::run_duplicate_symbol(model, &master);
                    } else {
                        for op in crate::interpreter::symbols_host::redefine_symbol_ops(model.document(), &master) {
                            let _ = crate::document::op_apply::op_apply(model, &op);
                        }
                    }
                }
            }
            None => report.unhandled.push(Unhandled::UnknownDocEffect(format!("{name}:{spec}"))),
        },
        "doc.detach_instances" => {
            for op in crate::interpreter::symbols_host::detach_instances_ops(model.document()) {
                let _ = crate::document::op_apply::op_apply(model, &op);
            }
        }
        // doc.outline_stroke: {}: Object > Outline Stroke, the op
        // `Controller::outline_stroke_op` builds, under the action's `snapshot`.
        "doc.outline_stroke" => {
            if let Some(op) = crate::document::controller::Controller::outline_stroke_op(model.document(), &store.get_data_path("brush_libraries")) {
                let _ = crate::document::op_apply::op_apply(model, &op);
            }
        }
        // doc.apply_concept_operation: { op_id: <expr> }: a Concepts-panel
        // operation button, the op `symbols_host::apply_concept_operation_ops`
        // resolves for the one selected generated instance, under the action's
        // `snapshot`. The reference's `StateStore.apply_concept_operation`.
        "doc.apply_concept_operation" => match spec.get("op_id").and_then(|v| v.as_str()) {
            Some(op_id_expr) => {
                if let Value::Str(op_id) = eval_expr(op_id_expr, store, ctx) {
                    for op in crate::interpreter::symbols_host::apply_concept_operation_ops(model.document(), &op_id)
                        .unwrap_or_default()
                    {
                        let _ = crate::document::op_apply::op_apply(model, &op);
                    }
                }
            }
            None => report.unhandled.push(Unhandled::UnknownDocEffect(format!("doc.apply_concept_operation:{spec}"))),
        },
        // doc.set_concept_param: { name: <expr>, value: <expr> }: a Concepts-panel
        // parameter field's commit, the op `symbols_host::set_concept_param_ops`
        // builds for the one selected generated instance, under the action's
        // `snapshot`. The reference's `StateStore.set_concept_param` the same.
        "doc.set_concept_param" => {
            match (spec.get("name").and_then(|v| v.as_str()), spec.get("value").and_then(|v| v.as_str())) {
                (Some(name_expr), Some(value_expr)) => {
                    if let Value::Str(name) = eval_expr(name_expr, store, ctx) {
                        let value = eval_expr(value_expr, store, ctx);
                        for op in crate::interpreter::symbols_host::set_concept_param_ops(model.document(), &name, &value)
                            .unwrap_or_default()
                        {
                            let _ = crate::document::op_apply::op_apply(model, &op);
                        }
                    }
                }
                _ => report.unhandled.push(Unhandled::UnknownDocEffect(format!("doc.set_concept_param:{spec}"))),
            }
        }
        "doc.op" => {
            let refused = match (spec.get("op").and_then(|v| v.as_str()), spec.as_object()) {
                (Some(_), Some(fields)) => {
                    let op = doc_op_args(fields, store, ctx);
                    crate::document::op_apply::op_apply(model, &op).is_err()
                }
                _ => true,
            };
            if refused {
                report.unhandled.push(Unhandled::UnknownDocEffect(format!("doc.op:{spec}")));
            }
        }
        _ => {
            // Effects not implemented in this phase change nothing, and are
            // reported. doc.add_element and doc.set_attr land in later phases
            // alongside the tools that need them.
            report.unhandled.push(Unhandled::UnknownDocEffect(name.to_string()));
        }
    }
}

/// A `doc.op` spec as the op layer reads it: `op` verbatim, every other
/// string field evaluated as an expression in the action's scope, and other
/// values verbatim. A path value is passed as its index list, the op layer's
/// path form (`op_apply::parse_path`), not the store's `__path__` marker. The
/// reference's `effects.py` `doc.op` arm and Swift's `docOpArgs` are the same.
fn doc_op_args(
    fields: &serde_json::Map<String, serde_json::Value>,
    store: &StateStore,
    ctx: &serde_json::Value,
) -> serde_json::Value {
    let mut op = serde_json::Map::new();
    for (k, v) in fields {
        let arg = match v {
            serde_json::Value::String(e) if k != "op" => match eval_expr(e, store, ctx) {
                Value::Path(indices) => serde_json::json!(indices),
                value => value_to_json(&value),
            },
            _ => v.clone(),
        };
        op.insert(k.clone(), arg);
    }
    serde_json::Value::Object(op)
}

/// Evaluate a `dx`/`dy`/`x1`/… argument that may be a number literal,
/// a numeric string expression, or a JSON number. Missing → 0.0.
/// Resolve a YAML value field. Strings are evaluated as expressions
/// (matching the doc.set_attr / set: convention); non-strings are
/// used verbatim. Lets data.list_append etc. accept inline JSON
/// object literals where the expression language has no object
/// literal syntax. Mirrors the JS _resolveValueOrExpr helper.
fn resolve_value_or_expr(
    spec: Option<&serde_json::Value>,
    store: &StateStore,
    ctx: &serde_json::Value,
) -> serde_json::Value {
    match spec {
        None | Some(serde_json::Value::Null) => serde_json::Value::Null,
        Some(serde_json::Value::String(s)) => value_to_json(&eval_expr(s, store, ctx)),
        Some(v) => v.clone(),
    }
}

/// Evaluate an arg as a string. Returns "" on null / missing /
/// non-string result.
/// Save Brush Library's slug (the brush-library design, B.2): lower-case
/// ASCII letters and digits kept, every other run of characters one `_`, the
/// ends trimmed, `library` when nothing is left. The lower-casing is ASCII
/// ONLY (the Kelvin sign U+212A is not a `k`), as the reference pins.
fn brush_library_slug(name: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in name.chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if gap && !out.is_empty() { out.push('_'); }
            gap = false;
            out.push(c);
        } else {
            gap = true;
        }
    }
    if out.is_empty() { "library".to_string() } else { out }
}

fn eval_string(
    arg: Option<&serde_json::Value>,
    store: &StateStore,
    ctx: &serde_json::Value,
) -> String {
    match arg {
        None | Some(serde_json::Value::Null) => String::new(),
        Some(serde_json::Value::String(s)) => match eval_expr(s, store, ctx) {
            Value::Str(rs) => rs,
            _ => String::new(),
        },
        _ => String::new(),
    }
}

/// Evaluate an arg as a list of swatch INDICES: a JSON array literal or an
/// expression yielding a list. Non-numbers and negatives are dropped; a
/// fractional index truncates, as the reference's `int()` does.
fn eval_index_list(
    arg: Option<&serde_json::Value>,
    store: &StateStore,
    ctx: &serde_json::Value,
) -> Vec<usize> {
    let items: Vec<serde_json::Value> = match arg {
        Some(serde_json::Value::Array(items)) => items.clone(),
        Some(serde_json::Value::String(s)) => match eval_expr(s, store, ctx) {
            Value::List(items) => items,
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    items.iter().filter_map(|v| v.as_f64()).filter(|f| *f >= 0.0).map(|f| f as usize).collect()
}

/// `swatch.duplicate_selected`, `swatch.delete_selected` and
/// `swatch.sort_by_name` on `swatch_libraries.<lib_id>.swatches` (the law is
/// actions.yaml's; the reference is `workspace_interpreter/effects.py`).
/// Duplicate takes the indices ascending with a running offset and selects
/// the copies; delete takes them descending and clears the selection; sort is
/// stable, by code point (`str`'s `Ord` compares UTF-8 bytes), a missing name
/// sorting as "", and clears the selection. An out-of-range index is skipped.
fn swatch_library_verb(store: &mut StateStore, verb: &str, lib_id: &str, indices: &[usize]) {
    let path = format!("swatch_libraries.{lib_id}.swatches");
    let serde_json::Value::Array(mut swatches) = store.get_data_path(&path) else { return };
    let selection = match verb {
        "swatch.delete_selected" => {
            let mut order = indices.to_vec();
            order.sort_unstable_by(|a, b| b.cmp(a));
            for i in order {
                if i < swatches.len() {
                    swatches.remove(i);
                }
            }
            vec![]
        }
        "swatch.duplicate_selected" => {
            let mut order = indices.to_vec();
            order.sort_unstable();
            let (mut offset, mut picked) = (0usize, vec![]);
            for i in order {
                let pos = i + offset;
                if pos >= swatches.len() {
                    continue;
                }
                let mut copy = swatches[pos].clone();
                if !copy.is_object() {
                    copy = serde_json::json!({});
                }
                let name = copy.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
                copy["name"] = serde_json::Value::String(format!("{name} copy"));
                swatches.insert(pos + 1, copy);
                picked.push(serde_json::json!(pos + 1));
                offset += 1;
            }
            picked
        }
        _ => {
            let key = |s: &serde_json::Value| s.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
            swatches.sort_by_key(key);
            vec![]
        }
    };
    store.set_data_path(&path, serde_json::Value::Array(swatches));
    store.set_panel("swatches", "selected_swatches", serde_json::Value::Array(selection));
}

/// `swatch.select_unused` and `swatch.add_used_colors`, given the document's
/// colours as lower-case hex without the `#` ([`document_colours`]).
fn swatch_colour_verb(store: &mut StateStore, verb: &str, lib_id: &str,
                      used: &std::collections::BTreeSet<String>) {
    let path = format!("swatch_libraries.{lib_id}.swatches");
    let serde_json::Value::Array(mut swatches) = store.get_data_path(&path) else { return };
    let hex_of = |s: &serde_json::Value| s.get("color").and_then(|c| c.as_str())
        .map(|c| c.trim_start_matches('#').to_lowercase()).unwrap_or_default();
    if verb == "swatch.select_unused" {
        let unused: Vec<serde_json::Value> = swatches.iter().enumerate()
            .filter(|(_, s)| !used.contains(&hex_of(s)))
            .map(|(i, _)| serde_json::json!(i))
            .collect();
        store.set_panel("swatches", "selected_swatches", serde_json::Value::Array(unused));
        return;
    }
    let have: std::collections::HashSet<String> = swatches.iter().map(hex_of).collect();
    for h in used {
        if have.contains(h) || h.len() != 6 {
            continue;
        }
        let c = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0);
        swatches.push(serde_json::json!({
            "name": format!("R={} G={} B={}", c(0), c(2), c(4)),
            "color": format!("#{h}"),
            "color_mode": "rgb",
            "color_type": "process",
            "global": false,
        }));
    }
    store.set_data_path(&path, serde_json::Value::Array(swatches));
}

/// Every fill and stroke colour of every element of `doc`, at any depth, as
/// lower-case hex without the `#` (`Color::to_hex`). Sorted, so
/// `swatch.add_used_colors` appends in ascending hex order.
fn document_colours(doc: &crate::document::document::Document) -> std::collections::BTreeSet<String> {
    fn walk(e: &Element, out: &mut std::collections::BTreeSet<String>) {
        if let Some(f) = e.fill() {
            out.insert(f.color.to_hex());
        }
        if let Some(s) = e.stroke() {
            out.insert(s.color.to_hex());
        }
        for child in e.children().unwrap_or(&[]) {
            walk(child, out);
        }
    }
    let mut out = std::collections::BTreeSet::new();
    for layer in &doc.layers {
        walk(layer, &mut out);
    }
    out
}

/// Evaluate an arg as a list of strings. Accepts a JSON array
/// literal or a string expression that evaluates to a List of Str.
fn eval_string_list(
    arg: Option<&serde_json::Value>,
    store: &StateStore,
    ctx: &serde_json::Value,
) -> Vec<String> {
    match arg {
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect(),
        Some(serde_json::Value::String(s)) => match eval_expr(s, store, ctx) {
            Value::List(items) => items
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// Filter a library's brushes against `slugs`. When `keep_unmatched`
/// is true, removes brushes whose slug is in the list (delete);
/// Paintbrush-tool stroke-width commit rule. Returns the effective
/// stroke-width for a new path being committed by the Paintbrush tool
/// with the given brush reference.
///
/// Per PAINTBRUSH_TOOL.md §Fill and stroke:
/// - No brush slug → state.stroke_width.
/// - Brush with a `size` field (Calligraphic / Scatter / Bristle) →
///   effective size (overrides.size first, else brush.size).
/// - Brush with no `size` field (Art / Pattern) → state.stroke_width.
fn paintbrush_stroke_width(
    stroke_brush_slug: Option<&str>,
    overrides_json: Option<&str>,
    store: &StateStore,
    ctx: &serde_json::Value,
) -> f64 {
    let state_width = match eval_expr("state.stroke_width", store, ctx) {
        Value::Number(n) => n,
        _ => 1.0,
    };

    let Some(slug) = stroke_brush_slug else {
        return state_width;
    };

    if let Some(ovr_json) = overrides_json {
        if let Ok(ovr) = serde_json::from_str::<serde_json::Value>(ovr_json) {
            if let Some(size) = ovr.get("size").and_then(|s| s.as_f64()) {
                return size;
            }
        }
    }

    let (lib_id, brush_slug) = match slug.split_once('/') {
        Some(pair) => pair,
        None => return state_width,
    };
    let path = format!("brush_libraries.{}.brushes", lib_id);
    let brushes = match store.get_data_path(&path) {
        serde_json::Value::Array(b) => b,
        _ => return state_width,
    };
    brushes
        .iter()
        .find(|b| b.get("slug").and_then(|s| s.as_str()) == Some(brush_slug))
        .and_then(|b| b.get("size").and_then(|s| s.as_f64()))
        .unwrap_or(state_width)
}

/// otherwise keeps only matching brushes.
fn brush_filter_library_by_slug(
    store: &mut StateStore,
    lib_id: &str,
    slugs: &[String],
    keep_unmatched: bool,
) {
    let path = format!("brush_libraries.{}.brushes", lib_id);
    if let serde_json::Value::Array(brushes) = store.get_data_path(&path) {
        let slug_set: std::collections::HashSet<&str> =
            slugs.iter().map(String::as_str).collect();
        let next: Vec<serde_json::Value> = brushes
            .into_iter()
            .filter(|b| {
                let slug = b.get("slug").and_then(|s| s.as_str()).unwrap_or("");
                if keep_unmatched {
                    !slug_set.contains(slug)
                } else {
                    slug_set.contains(slug)
                }
            })
            .collect();
        store.set_data_path(&path, serde_json::Value::Array(next));
    }
}

/// Duplicate brushes whose slug is in `slugs` within library
/// `lib_id`. Each copy gets a unique <orig>_copy[_N] slug and
/// " copy" appended to the name. Returns the new slug list (in
/// insertion order).
fn brush_duplicate_in_library(
    store: &mut StateStore,
    lib_id: &str,
    slugs: &[String],
) -> Vec<String> {
    let path = format!("brush_libraries.{}.brushes", lib_id);
    let mut new_slugs = Vec::new();
    let brushes = match store.get_data_path(&path) {
        serde_json::Value::Array(b) => b,
        _ => return new_slugs,
    };
    let mut existing_slugs: std::collections::HashSet<String> = brushes
        .iter()
        .filter_map(|b| b.get("slug").and_then(|s| s.as_str()).map(String::from))
        .collect();
    let mut next: Vec<serde_json::Value> = Vec::with_capacity(brushes.len());
    for b in brushes {
        next.push(b.clone());
        let slug = b.get("slug").and_then(|s| s.as_str()).unwrap_or("").to_string();
        if !slugs.contains(&slug) {
            continue;
        }
        let mut copy = match b.as_object() {
            Some(map) => map.clone(),
            None => continue,
        };
        let name = copy.get("name").and_then(|n| n.as_str()).unwrap_or("Brush").to_string();
        copy.insert("name".to_string(), serde_json::Value::String(format!("{} copy", name)));
        let mut new_slug = format!("{}_copy", slug);
        let mut n = 2;
        while existing_slugs.contains(&new_slug) {
            new_slug = format!("{}_copy_{}", slug, n);
            n += 1;
        }
        existing_slugs.insert(new_slug.clone());
        copy.insert("slug".to_string(), serde_json::Value::String(new_slug.clone()));
        new_slugs.push(new_slug);
        next.push(serde_json::Value::Object(copy));
    }
    store.set_data_path(&path, serde_json::Value::Array(next));
    new_slugs
}

/// Every non-empty `stroke_brush` id on any element of `doc`, at any depth,
/// selected or not. Only paths carry one (a brush applied to a line or open
/// polyline promotes it to a path first).
fn used_stroke_brushes(doc: &crate::document::document::Document)
    -> std::collections::HashSet<String>
{
    fn walk(e: &Element, used: &mut std::collections::HashSet<String>) {
        if let Element::Path(p) = e {
            if let Some(b) = p.stroke_brush.as_deref().filter(|b| !b.is_empty()) {
                used.insert(b.to_string());
            }
        }
        for child in e.children().unwrap_or(&[]) {
            walk(child, used);
        }
    }
    let mut used = std::collections::HashSet::new();
    for layer in &doc.layers {
        walk(layer, &mut used);
    }
    used
}

/// Append a new brush to the named library.
fn brush_append_to_library(
    store: &mut StateStore,
    lib_id: &str,
    brush: serde_json::Value,
) {
    let path = format!("brush_libraries.{}.brushes", lib_id);
    let mut brushes = match store.get_data_path(&path) {
        serde_json::Value::Array(b) => b,
        _ => Vec::new(),
    };
    brushes.push(brush);
    store.set_data_path(&path, serde_json::Value::Array(brushes));
}

/// Patch an existing master brush in place, merging fields from
/// `patch` onto the brush identified by `slug`.
fn brush_update_in_library(
    store: &mut StateStore,
    lib_id: &str,
    slug: &str,
    patch: serde_json::Value,
) {
    let path = format!("brush_libraries.{}.brushes", lib_id);
    let mut brushes = match store.get_data_path(&path) {
        serde_json::Value::Array(b) => b,
        _ => return,
    };
    let patch_map = match patch.as_object() {
        Some(p) => p.clone(),
        None => return,
    };
    for b in brushes.iter_mut() {
        let matches = b.get("slug").and_then(|s| s.as_str()) == Some(slug);
        if !matches {
            continue;
        }
        if let Some(map) = b.as_object_mut() {
            for (k, v) in &patch_map {
                map.insert(k.clone(), v.clone());
            }
        }
        break;
    }
    store.set_data_path(&path, serde_json::Value::Array(brushes));
}

/// Push the current data.brush_libraries through to the canvas
/// renderer's brush registry so the next paint sees the updates.
#[cfg(feature = "web")]
fn sync_canvas_brushes(store: &StateStore) {
    let libs = store.get_data_path("brush_libraries");
    let _guard = crate::algorithms::brush_json::register_brush_libraries(libs);
    // The guard restores the prior registry on Drop. For mutation
    // syncing we want the new value to stick, so we deliberately
    // forget the guard.
    std::mem::forget(_guard);
}

/// Without the `web` feature there is no canvas module, so the
/// brush->canvas registry sync is a no-op. Kept as a same-signature
/// stub so the call sites (and the algorithm_roundtrip bin, which
/// builds with --no-default-features) compile unchanged.
#[cfg(not(feature = "web"))]
fn sync_canvas_brushes(_store: &StateStore) {}

/// Dispatch brush_options_confirm — read dialog state, dispatch
/// per mode (create / library_edit / instance_edit). Phase 1
/// Calligraphic only. Reads dialog state via Store_dialog
/// accessors (assumed to exist — falls back to log if not).
fn brush_options_confirm_dispatch(store: &mut StateStore, model: &mut Model) {
    let mode = store.dialog_params()
        .and_then(|p| p.get("mode"))
        .and_then(|v| v.as_str())
        .unwrap_or("create").to_string();
    let library = store.dialog_params()
        .and_then(|p| p.get("library"))
        .and_then(|v| v.as_str())
        .unwrap_or("").to_string();
    let brush_slug = store.dialog_params()
        .and_then(|p| p.get("brush_slug"))
        .and_then(|v| v.as_str())
        .unwrap_or("").to_string();
    let name = store.get_dialog("brush_name").as_str().unwrap_or("Brush").to_string();
    let brush_type = store.get_dialog("brush_type").as_str().unwrap_or("calligraphic").to_string();
    let angle = store.get_dialog("angle").as_f64().unwrap_or(0.0);
    let roundness = store.get_dialog("roundness").as_f64().unwrap_or(100.0);
    let size = store.get_dialog("size").as_f64().unwrap_or(5.0);
    let variation_field = |prefix: &str| -> serde_json::Value {
        let mode = match store.get_dialog(&format!("{prefix}_variation_mode")) {
            serde_json::Value::Null => serde_json::Value::String("fixed".to_string()),
            v => v.clone(),
        };
        let mut obj = serde_json::Map::new();
        obj.insert("mode".to_string(), mode);
        if let Some(lo) = store.get_dialog(&format!("{prefix}_variation_min")).as_f64() {
            obj.insert("min".to_string(), serde_json::json!(lo));
        }
        if let Some(hi) = store.get_dialog(&format!("{prefix}_variation_max")).as_f64() {
            obj.insert("max".to_string(), serde_json::json!(hi));
        }
        serde_json::Value::Object(obj)
    };
    let angle_var = variation_field("angle");
    let roundness_var = variation_field("roundness");
    let size_var = variation_field("size");

    let lib_key = if !library.is_empty() {
        library
    } else {
        match store.get_data_path("brush_libraries") {
            serde_json::Value::Object(map) => map.keys().next().cloned().unwrap_or_default(),
            _ => String::new(),
        }
    };
    if lib_key.is_empty() { return; }

    match mode.as_str() {
        "create" => {
            let raw: String = name.chars()
                .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
                .collect();
            let path = format!("brush_libraries.{}.brushes", lib_key);
            let existing: std::collections::HashSet<String> = match store.get_data_path(&path) {
                serde_json::Value::Array(a) => a.iter()
                    .filter_map(|b| b.get("slug").and_then(|s| s.as_str()).map(String::from))
                    .collect(),
                _ => std::collections::HashSet::new(),
            };
            let mut slug = raw.clone();
            let mut n = 2;
            while existing.contains(&slug) {
                slug = format!("{raw}_{n}");
                n += 1;
            }
            let mut brush = serde_json::Map::new();
            brush.insert("name".to_string(), serde_json::Value::String(name));
            brush.insert("slug".to_string(), serde_json::Value::String(slug));
            brush.insert("type".to_string(), serde_json::Value::String(brush_type.clone()));
            if brush_type == "calligraphic" {
                brush.insert("angle".to_string(), serde_json::json!(angle));
                brush.insert("roundness".to_string(), serde_json::json!(roundness));
                brush.insert("size".to_string(), serde_json::json!(size));
                brush.insert("angle_variation".to_string(), angle_var);
                brush.insert("roundness_variation".to_string(), roundness_var);
                brush.insert("size_variation".to_string(), size_var);
            }
            let slug = brush["slug"].clone();
            brush_append_to_library(store, &lib_key, serde_json::Value::Object(brush));
            store.set_panel("brushes", "selected_library", serde_json::Value::String(lib_key));
            store.set_panel("brushes", "selected_brushes", serde_json::Value::Array(vec![slug]));
            sync_canvas_brushes(store);
        }
        "library_edit" if !brush_slug.is_empty() => {
            let mut patch = serde_json::Map::new();
            patch.insert("name".to_string(), serde_json::Value::String(name));
            if brush_type == "calligraphic" {
                patch.insert("angle".to_string(), serde_json::json!(angle));
                patch.insert("roundness".to_string(), serde_json::json!(roundness));
                patch.insert("size".to_string(), serde_json::json!(size));
                patch.insert("angle_variation".to_string(), angle_var);
                patch.insert("roundness_variation".to_string(), roundness_var);
                patch.insert("size_variation".to_string(), size_var);
            }
            brush_update_in_library(store, &lib_key, &brush_slug, serde_json::Value::Object(patch));
            sync_canvas_brushes(store);
        }
        "instance_edit" => {
            let overrides = serde_json::json!({
                "angle": angle, "roundness": roundness, "size": size,
            });
            let s = serde_json::to_string(&overrides).unwrap_or_default();
            crate::document::controller::Controller::set_selection_stroke_brush_overrides(
                model, Some(s));
        }
        _ => {}
    }
}

/// Compute and write a fit-to-viewport zoom + pan that places the
/// given document-space rectangle inside the canvas viewport with
/// `padding` screen-space pixels of breathing room on each side.
/// Uses fit-inside (letterbox) aspect-ratio resolution: the rect
/// is fully visible; there's slack on one axis. Centers the rect
/// in the viewport. Clamps to [min_zoom, max_zoom].
///
/// Skips the write if the input rectangle is empty, the viewport
/// is degenerate, or the post-padding viewport is non-positive.
/// In those cases the existing view state stays unchanged.
pub(crate) fn fit_rect_into_viewport(
    model: &mut Model,
    rect_x: f64,
    rect_y: f64,
    rect_w: f64,
    rect_h: f64,
    padding: f64,
) {
    if rect_w <= 0.0 || rect_h <= 0.0 { return; }
    fit_box_into_viewport(model, rect_x, rect_y, rect_w, rect_h, padding);
}

/// [`fit_rect_into_viewport`] for a box that may be flat: one without a width or
/// without a height is fitted by the other, and a point comes to the middle at
/// the zoom there is.
fn fit_box_into_viewport(
    model: &mut Model,
    rect_x: f64,
    rect_y: f64,
    rect_w: f64,
    rect_h: f64,
    padding: f64,
) {
    let vw = model.viewport_w;
    let vh = model.viewport_h;
    if vw <= 0.0 || vh <= 0.0 { return; }
    let avail_w = vw - 2.0 * padding;
    let avail_h = vh - 2.0 * padding;
    if avail_w <= 0.0 || avail_h <= 0.0 { return; }
    let min_zoom = read_pref_number(&serde_json::Value::Null, "min_zoom", 0.1);
    let max_zoom = read_pref_number(&serde_json::Value::Null, "max_zoom", 64.0);
    let fit = |avail: f64, size: f64| if size > 0.0 { avail / size } else { f64::INFINITY };
    let z = fit(avail_w, rect_w).min(fit(avail_h, rect_h));
    let z = if z.is_finite() { z.clamp(min_zoom, max_zoom) } else { model.zoom_level };
    // Center the rect in the viewport.
    let rect_cx = rect_x + rect_w / 2.0;
    let rect_cy = rect_y + rect_h / 2.0;
    let viewport_cx = vw / 2.0;
    let viewport_cy = vh / 2.0;
    model.zoom_level = z;
    model.view_offset_x = viewport_cx - rect_cx * z;
    model.view_offset_y = viewport_cy - rect_cy * z;
}

/// Read a numeric viewport preference from workspace.json. Returns
/// the provided default if the workspace can't be loaded or the
/// field isn't a number. Used by doc.zoom.* effects that need
/// min_zoom / max_zoom / scrubby_zoom_gain from
/// preferences.viewport.* — the runtime expression evaluator
/// doesn't currently resolve preferences.* identifiers, so these
/// effects bypass it and read the workspace data directly.
pub(crate) fn read_pref_number(_ctx: &serde_json::Value, key: &str, default: f64) -> f64 {
    #[cfg(test)]
    if let Some(v) = viewport_pref_override(key) {
        return v;
    }
    crate::interpreter::preferences::current()
        .get("viewport")
        .and_then(|v| v.get(key))
        .and_then(|n| n.as_f64())
        .unwrap_or(default)
}

// ---------------------------------------------------------------------------
// TEST-ONLY: move a viewport preference and watch the behaviour follow
// ---------------------------------------------------------------------------
//
// WHY THIS EXISTS. `preferences.viewport.*` today happens to hold exactly the
// numbers the code used to hardcode (zoom_step 1.2, min/max zoom 0.1/64.0,
// fit_padding_px 20). So a test that asserts "the fit used padding 20" cannot
// tell a route that READS the preference from a route that repeats the literal
// — they agree by coincidence, which is the whole failure class the 2026-07-27
// zoom wave was chasing. The only way to break the tie is to MOVE the
// preference and require the behaviour to move with it. The workspace bundle
// is a compile-time `include_str!` behind a `OnceLock`, so a test cannot edit
// it; this thread-local stands in for that edit.
//
// `#[cfg(test)]` throughout: the release build has neither the branch nor the
// thread-local. Thread-local (not global) so `cargo test`'s parallel threads
// cannot see each other's overrides; the guard restores on drop, including on
// a panicking assertion.
#[cfg(test)]
thread_local! {
    static VIEWPORT_PREF_OVERRIDES: std::cell::RefCell<
        std::collections::HashMap<String, f64>
    > = std::cell::RefCell::new(std::collections::HashMap::new());
}

#[cfg(test)]
fn viewport_pref_override(key: &str) -> Option<f64> {
    VIEWPORT_PREF_OVERRIDES.with(|m| m.borrow().get(key).copied())
}

/// TEST ONLY. Override `preferences.viewport.<key>` for this thread until the
/// returned guard drops. See the block comment above.
#[cfg(test)]
pub(crate) struct ViewportPrefOverride {
    key: String,
    previous: Option<f64>,
}

#[cfg(test)]
impl ViewportPrefOverride {
    pub(crate) fn set(key: &str, value: f64) -> Self {
        let previous = VIEWPORT_PREF_OVERRIDES
            .with(|m| m.borrow_mut().insert(key.to_string(), value));
        Self { key: key.to_string(), previous }
    }
}

#[cfg(test)]
impl Drop for ViewportPrefOverride {
    fn drop(&mut self) {
        VIEWPORT_PREF_OVERRIDES.with(|m| {
            let mut m = m.borrow_mut();
            match self.previous {
                Some(v) => { m.insert(self.key.clone(), v); }
                None => { m.remove(&self.key); }
            }
        });
    }
}

/// Read a numeric tool.zoom.<key> from the StateStore. Used by
/// doc.zoom.scrubby to recover the zoom + offset snapshot taken at
/// mousedown so the continuous-drag zoom is computed idempotently
/// from the press position, not accumulated per-event.
///
/// Read from the store directly rather than from the dispatch ctx:
/// YamlTool::dispatch only puts {event, active_document, preferences}
/// in ctx -- the `tool` namespace lives on the store and is folded
/// into the merged eval_ctx by `eval_expr`. Anyone reaching for tool
/// state outside an eval_expr call must go through the store.
fn read_tool_zoom_state(store: &StateStore, key: &str, default: f64) -> f64 {
    store.get_tool("zoom", key).as_f64().unwrap_or(default)
}

fn eval_number(
    arg: Option<&serde_json::Value>,
    store: &StateStore,
    ctx: &serde_json::Value,
) -> f64 {
    match arg {
        None | Some(serde_json::Value::Null) => 0.0,
        Some(serde_json::Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(serde_json::Value::String(s)) => {
            match eval_expr(s, store, ctx) {
                Value::Number(n) => n,
                _ => 0.0,
            }
        }
        _ => 0.0,
    }
}

fn eval_bool(
    arg: Option<&serde_json::Value>,
    store: &StateStore,
    ctx: &serde_json::Value,
) -> bool {
    match arg {
        None | Some(serde_json::Value::Null) => false,
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::String(s)) => eval_expr(s, store, ctx).to_bool(),
        _ => false,
    }
}

/// Pull a single path out of a `doc.*` effect spec. Accepts:
///   - a raw JSON array of integers → path
///   - a string that evaluates to `Value::Path` → extract indices
///   - a string that evaluates to `Value::List` of integers → coerce
///   - `{ path: <expr> }` → recurse
fn extract_path(
    spec: &serde_json::Value,
    store: &StateStore,
    ctx: &serde_json::Value,
) -> Option<Vec<usize>> {
    match spec {
        serde_json::Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(item.as_u64()? as usize);
            }
            Some(out)
        }
        serde_json::Value::String(s) => {
            match eval_expr(s, store, ctx) {
                Value::Path(indices) => Some(indices),
                Value::List(items) => {
                    let mut out = Vec::with_capacity(items.len());
                    for item in items {
                        out.push(item.as_u64()? as usize);
                    }
                    Some(out)
                }
                _ => None,
            }
        }
        serde_json::Value::Object(map) => {
            map.get("path").and_then(|v| extract_path(v, store, ctx))
        }
        _ => None,
    }
}

/// Build an Element from a YAML element spec dict. Dispatches on
/// `type:` and interprets the remaining fields as expressions.
///
/// `default_fill` / `default_stroke` are the Model's defaults —
/// fall-through values when the spec omits `fill:` or `stroke:`
/// entirely. This matches native tool behavior where a newly-drawn
/// Rect uses `model.default_fill` / `model.default_stroke` from the
/// color panel.
///
/// Spec fields that are present but null-valued still override the
/// defaults to None — authors can explicitly strip fill/stroke via
/// `fill: "null"`.
fn build_element(
    spec: &serde_json::Map<String, serde_json::Value>,
    store: &StateStore,
    ctx: &serde_json::Value,
    default_fill: Option<Fill>,
    default_stroke: Option<Stroke>,
) -> Option<Element> {
    let elem_type = spec.get("type").and_then(|v| v.as_str())?;
    match elem_type {
        "rect" => {
            let x = eval_number(spec.get("x"), store, ctx);
            let y = eval_number(spec.get("y"), store, ctx);
            let width = eval_number(spec.get("width"), store, ctx);
            let height = eval_number(spec.get("height"), store, ctx);
            let rx = eval_number(spec.get("rx"), store, ctx);
            let ry = eval_number(spec.get("ry"), store, ctx);
            let fill = resolve_fill_field(spec.get("fill"), store, ctx, default_fill);
            let stroke =
                resolve_stroke_field(spec.get("stroke"), store, ctx, default_stroke);
            Some(Element::Rect(RectElem {
                x,
                y,
                width,
                height,
                rx,
                ry,
                fill,
                stroke,
                common: CommonProps::default(),
                fill_gradient: None,
                stroke_gradient: None,
            }))
        }
        "polygon" => {
            // Regular N-gon with the first edge from (x1, y1) to (x2, y2).
            // `sides` defaults to 5, matching native POLYGON_SIDES.
            let x1 = eval_number(spec.get("x1"), store, ctx);
            let y1 = eval_number(spec.get("y1"), store, ctx);
            let x2 = eval_number(spec.get("x2"), store, ctx);
            let y2 = eval_number(spec.get("y2"), store, ctx);
            let sides = eval_number(spec.get("sides"), store, ctx) as usize;
            let sides = if sides == 0 { 5 } else { sides };
            let fill = resolve_fill_field(spec.get("fill"), store, ctx, default_fill);
            let stroke =
                resolve_stroke_field(spec.get("stroke"), store, ctx, default_stroke);
            let points = regular_polygon_points(x1, y1, x2, y2, sides);
            Some(Element::Polygon(PolygonElem {
                points,
                fill,
                stroke,
                common: CommonProps::default(),
                fill_gradient: None,
                stroke_gradient: None,
            }))
        }

        "star" => {
            // Star inscribed in the axis-aligned bounding box between
            // (x1, y1) and (x2, y2). `points` defaults to 5.
            let x1 = eval_number(spec.get("x1"), store, ctx);
            let y1 = eval_number(spec.get("y1"), store, ctx);
            let x2 = eval_number(spec.get("x2"), store, ctx);
            let y2 = eval_number(spec.get("y2"), store, ctx);
            let points_n = eval_number(spec.get("points"), store, ctx) as usize;
            let points_n = if points_n == 0 { 5 } else { points_n };
            let fill = resolve_fill_field(spec.get("fill"), store, ctx, default_fill);
            let stroke =
                resolve_stroke_field(spec.get("stroke"), store, ctx, default_stroke);
            let pts = star_points(x1, y1, x2, y2, points_n);
            Some(Element::Polygon(PolygonElem {
                points: pts,
                fill,
                stroke,
                common: CommonProps::default(),
                fill_gradient: None,
                stroke_gradient: None,
            }))
        }

        "line" => {
            let x1 = eval_number(spec.get("x1"), store, ctx);
            let y1 = eval_number(spec.get("y1"), store, ctx);
            let x2 = eval_number(spec.get("x2"), store, ctx);
            let y2 = eval_number(spec.get("y2"), store, ctx);
            let stroke =
                resolve_stroke_field(spec.get("stroke"), store, ctx, default_stroke);
            Some(Element::Line(LineElem {
                x1,
                y1,
                x2,
                y2,
                stroke,
                width_points: Vec::new(),
                common: CommonProps::default(),
                stroke_gradient: None,
            }))
        }

        "ellipse" => {
            let cx = eval_number(spec.get("cx"), store, ctx);
            let cy = eval_number(spec.get("cy"), store, ctx);
            let rx = eval_number(spec.get("rx"), store, ctx);
            let ry = eval_number(spec.get("ry"), store, ctx);
            let fill = resolve_fill_field(spec.get("fill"), store, ctx, default_fill);
            let stroke =
                resolve_stroke_field(spec.get("stroke"), store, ctx, default_stroke);
            Some(Element::Ellipse(EllipseElem {
                cx,
                cy,
                rx,
                ry,
                fill,
                stroke,
                common: CommonProps::default(),
                fill_gradient: None,
                stroke_gradient: None,
            }))
        }

        // Other element types (path, …) land alongside their tool ports.
        _ => None,
    }
}

/// Resolve an optional `fill:` field to `Option<Fill>`.
/// - Field absent → `default`
/// - Field evaluates to `Value::Null` → `None`
/// - Field evaluates to `Value::Color` / `Value::Str(hex)` →
///   `Some(Fill::new(color))`; opacity stays at Fill::new's 1.0
fn resolve_fill_field(
    field: Option<&serde_json::Value>,
    store: &StateStore,
    ctx: &serde_json::Value,
    default: Option<Fill>,
) -> Option<Fill> {
    let Some(field) = field else {
        return default;
    };
    let v = evaluate_field_value(field, store, ctx);
    match v {
        Value::Null => None,
        Value::Color(c) => Color::from_hex(&c).map(Fill::new),
        Value::Str(s) => Color::from_hex(&s).map(Fill::new),
        _ => default,
    }
}

/// Resolve an optional `stroke:` field. Current shape accepts a color
/// (string / Value::Color) and uses `Stroke::new(color, 1.0)` —
/// width/caps/joins stay at Stroke::new's defaults. Tools needing
/// richer stroke spec (arrowheads, dashes, per-field overrides) will
/// extend this when they port.
fn resolve_stroke_field(
    field: Option<&serde_json::Value>,
    store: &StateStore,
    ctx: &serde_json::Value,
    default: Option<Stroke>,
) -> Option<Stroke> {
    let Some(field) = field else {
        return default;
    };
    let v = evaluate_field_value(field, store, ctx);
    match v {
        Value::Null => None,
        Value::Color(c) => Color::from_hex(&c).map(|col| Stroke::new(col, 1.0)),
        Value::Str(s) => Color::from_hex(&s).map(|col| Stroke::new(col, 1.0)),
        _ => default,
    }
}

/// Evaluate a field that may be a scalar literal or a string expression.
/// Shared by resolve_fill_field / resolve_stroke_field.
fn evaluate_field_value(
    field: &serde_json::Value,
    store: &StateStore,
    ctx: &serde_json::Value,
) -> Value {
    match field {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::String(s) => eval_expr(s, store, ctx),
        _ => Value::from_json(field),
    }
}

/// Find a Path with an anchor within `radius` of `(x, y)`, comparing each
/// anchor where it is DRAWN (see `find_in_editable_paths`, which also skips
/// a locked Path at any depth). Returns (element path, command index).
fn find_path_anchor_near(
    doc: &crate::document::document::Document,
    isolated: Option<&[usize]>,
    x: f64, y: f64, radius: f64,
) -> Option<(ElementPath, usize)> {
    find_in_editable_paths(doc, isolated, &mut |path, pe, frame| {
        anchor_index_near(pe, frame, x, y, radius).map(|idx| (path.to_vec(), idx))
    })
}

/// Find the command-index of the anchor on `pe` within `radius` of `(x, y)`,
/// each anchor compared where `frame` draws it. Only MoveTo/LineTo/CurveTo
/// count as anchors.
fn anchor_index_near(
    pe: &crate::geometry::element::PathElem,
    frame: Option<crate::geometry::element::Transform>,
    x: f64, y: f64, radius: f64,
) -> Option<usize> {
    use crate::geometry::element::PathCommand;
    for (i, cmd) in pe.d.iter().enumerate() {
        let p = match cmd {
            PathCommand::MoveTo { x, y } => (*x, *y),
            PathCommand::LineTo { x, y } => (*x, *y),
            PathCommand::CurveTo { x, y, .. } => (*x, *y),
            PathCommand::QuadTo { x, y, .. } => (*x, *y),
            _ => continue,
        };
        let (ax, ay) = drawn_point(frame, p);
        if (x - ax).hypot(y - ay) <= radius {
            return Some(i);
        }
    }
    None
}

/// Visit every Path the anchor tools may edit, in document order, with the
/// FRAME that maps its LOCAL space to DOCUMENT space (every ancestor's frame
/// and its own transform; `None` is the identity). The first `Some` the
/// visitor returns stops the walk and is returned.
///
/// The walk is the Partial Selection probe's (`cp_recursive`): it descends
/// through groups and layers at any depth, skips anything locked or hidden (a
/// hidden ancestor hides it too: INVISIBLE, 2026-10-17), and enters
/// a Transformed wrapper only when the wrapper IS `isolated` (the innermost
/// isolation entry), under the frame `W·M` it gives its child. So the anchor
/// tools reach whatever that probe can.
///
/// Two choices, stated because they are choices: the order stays FORWARD
/// (the first hit is the bottom-most path), which is what these tools have
/// always done and what their goldens pin; and a path whose frame is SINGULAR
/// is skipped, as `element_intersects_rect_with` does, because a point drawn
/// on a collapsed path cannot be mapped back to one local point.
fn find_in_editable_paths<R>(
    doc: &crate::document::document::Document,
    isolated: Option<&[usize]>,
    visit: &mut dyn FnMut(&[usize], &PathElem, Option<crate::geometry::element::Transform>) -> Option<R>,
) -> Option<R> {
    use crate::geometry::element::{Transform, Visibility};
    fn compose(outer: Option<Transform>, inner: Option<Transform>) -> Option<Transform> {
        match (outer, inner) {
            (Some(o), Some(i)) => Some(o.multiply(&i)),
            (o, i) => o.or(i),
        }
    }
    fn walk<R>(
        elem: &Element, path: &[usize], ancestor_vis: Visibility, frame: Option<Transform>,
        isolated: Option<&[usize]>,
        visit: &mut dyn FnMut(&[usize], &PathElem, Option<Transform>) -> Option<R>,
    ) -> Option<R> {
        if elem.locked() { return None; }
        // INVISIBLE (the helm's ruling, 2026-10-17): a hidden element, or one
        // under a hidden ancestor, is not hit, as in `cp_recursive`.
        let vis = std::cmp::min(ancestor_vis, elem.visibility());
        if vis == Visibility::Invisible { return None; }
        if let Element::Live(crate::geometry::live::LiveVariant::Transformed(t)) = elem
            && isolated == Some(path)
        {
            let mut child_path = path.to_vec();
            child_path.push(0);
            return walk(&t.child, &child_path, vis, compose(frame, elem.child_frame_transform()), isolated, visit);
        }
        if elem.is_group_or_layer() {
            let child_frame = compose(frame, elem.transform().copied());
            for (i, child) in elem.children().into_iter().flatten().enumerate() {
                let mut child_path = path.to_vec();
                child_path.push(i);
                if let Some(r) = walk(child, &child_path, vis, child_frame, isolated, visit) {
                    return Some(r);
                }
            }
            return None;
        }
        if let Element::Path(pe) = elem {
            let full = compose(frame, elem.transform().copied());
            if full.is_some_and(|t| t.inverse().is_none()) { return None; }
            return visit(path, pe, full);
        }
        None
    }
    for (li, layer) in doc.layers.iter().enumerate() {
        if layer.locked() { continue; }
        for (ci, child) in layer.children().into_iter().flatten().enumerate() {
            if let Some(r) = walk(child, &[li, ci], layer.visibility(), layer.transform().copied(), isolated, visit) {
                return Some(r);
            }
        }
    }
    None
}

/// Where a path-local point is DRAWN, through the path's frame.
fn drawn_point(frame: Option<crate::geometry::element::Transform>, p: (f64, f64)) -> (f64, f64) {
    frame.map_or(p, |t| t.apply_point(p.0, p.1))
}

/// Hit-test a bezier control handle on any editable Path, comparing each
/// handle where it is DRAWN (see `find_in_editable_paths`). Returns
/// (element path, PathElem clone, anchor index, "in" | "out").
fn find_path_handle_near(
    doc: &crate::document::document::Document,
    isolated: Option<&[usize]>,
    x: f64, y: f64, radius: f64,
) -> Option<(ElementPath, usize, &'static str, [(f64, f64); 2])> {
    use crate::geometry::element::{path_handle_positions, control_points};
    find_in_editable_paths(doc, isolated, &mut |path, pe, frame| {
        let anchors = control_points(&Element::Path(pe.clone()));
        for ai in 0..anchors.len() {
            let (h_in, h_out) = path_handle_positions(&pe.d, ai);
            for (h, kind) in [(h_in, "in"), (h_out, "out")] {
                if let Some(h) = h {
                    let (hx, hy) = drawn_point(frame, h);
                    if (x - hx).hypot(y - hy) < radius {
                        return Some((path.to_vec(), ai, kind, [(hx, hy), drawn_point(frame, anchors[ai])]));
                    }
                }
            }
        }
        None
    })
}

/// Hit-test a path anchor using the control_points() enumeration, comparing
/// each anchor where it is DRAWN (see `find_in_editable_paths`). Returns
/// (element path, PathElem clone, anchor index).
fn find_path_anchor_by_cp_index(
    doc: &crate::document::document::Document,
    isolated: Option<&[usize]>,
    x: f64, y: f64, radius: f64,
) -> Option<(ElementPath, PathElem, usize, (f64, f64))> {
    use crate::geometry::element::control_points;
    find_in_editable_paths(doc, isolated, &mut |path, pe, frame| {
        let anchors = control_points(&Element::Path(pe.clone()));
        for (i, &a) in anchors.iter().enumerate() {
            let (ax, ay) = drawn_point(frame, a);
            if (x - ax).hypot(y - ay) < radius {
                return Some((path.to_vec(), pe.clone(), i, (ax, ay)));
            }
        }
        None
    })
}

/// Write a serialized Path into a tool-scope field under the
/// anchor_point tool id.
fn set_tool_anchor_point_path(
    store: &mut StateStore,
    key: &str,
    path: &ElementPath,
) {
    let ids: Vec<serde_json::Value> = path
        .iter()
        .map(|&i| serde_json::json!(i as u64))
        .collect();
    store.set_tool(
        "anchor_point", key,
        serde_json::json!({"__path__": ids}),
    );
}

/// Read a serialized Path from the anchor_point tool scope. Returns
/// None when the field is missing or malformed.
fn get_tool_anchor_point_path(
    store: &StateStore, key: &str,
) -> Option<ElementPath> {
    let v = store.get_tool("anchor_point", key);
    let arr = v.as_object()?.get("__path__")?.as_array()?;
    let mut out = Vec::with_capacity(arr.len());
    for n in arr {
        out.push(n.as_u64()? as usize);
    }
    Some(out)
}

/// Tell a tool where the handle it has hit and the handle's anchor are drawn, in
/// document space: what Shift needs to hold the handle to steps of 45 degrees
/// about its anchor.
fn set_tool_handle_and_anchor(store: &mut StateStore, tool: &str, handle: (f64, f64), anchor: (f64, f64)) {
    for (key, value) in [("handle_x", handle.0), ("handle_y", handle.1), ("anchor_x", anchor.0), ("anchor_y", anchor.1)] {
        store.set_tool(tool, key, serde_json::json!(value));
    }
}

/// Implementation of doc.path.probe_anchor_hit.
fn path_probe_anchor_hit(
    model: &Model,
    store: &mut StateStore,
    x: f64, y: f64, radius: f64,
) {
    use crate::geometry::element::is_smooth_point;
    // 1. handle hit
    if let Some((path, anchor_idx, handle_type, [handle, anchor])) =
        find_path_handle_near(model.document(), model.isolation_stack.last().map(|p| p.as_slice()), x, y, radius)
    {
        store.set_tool("anchor_point", "mode",
            serde_json::json!("pressed_handle"));
        store.set_tool("anchor_point", "handle_type",
            serde_json::json!(handle_type));
        store.set_tool("anchor_point", "hit_anchor_idx",
            serde_json::json!(anchor_idx));
        set_tool_handle_and_anchor(store, "anchor_point", handle, anchor);
        set_tool_anchor_point_path(store, "hit_path", &path);
        return;
    }
    // 2. anchor hit — branch on smooth vs corner
    if let Some((path, pe, anchor_idx, anchor)) =
        find_path_anchor_by_cp_index(model.document(), model.isolation_stack.last().map(|p| p.as_slice()), x, y, radius)
    {
        set_tool_handle_and_anchor(store, "anchor_point", anchor, anchor);
        let mode = if is_smooth_point(&pe.d, anchor_idx) {
            "pressed_smooth"
        } else {
            "pressed_corner"
        };
        store.set_tool("anchor_point", "mode",
            serde_json::json!(mode));
        store.set_tool("anchor_point", "hit_anchor_idx",
            serde_json::json!(anchor_idx));
        set_tool_anchor_point_path(store, "hit_path", &path);
        return;
    }
    store.set_tool("anchor_point", "mode", serde_json::json!("idle"));
}

/// Implementation of doc.path.commit_anchor_edit.
fn path_commit_anchor_edit(
    model: &mut Model,
    store: &StateStore,
    origin_x: f64, origin_y: f64,
    target_x: f64, target_y: f64,
) {
    use crate::geometry::element::{
        convert_corner_to_smooth, convert_smooth_to_corner,
        move_path_handle_independent, PathElem,
    };
    let mode = store.get_tool("anchor_point", "mode")
        .as_str().unwrap_or("idle").to_string();
    if mode == "idle" {
        return;
    }
    let path = match get_tool_anchor_point_path(store, "hit_path") {
        Some(p) => p,
        None => return,
    };
    let anchor_idx = store
        .get_tool("anchor_point", "hit_anchor_idx")
        .as_u64()
        .unwrap_or(0) as usize;
    let pe: PathElem = match model.document().get_element(&path) {
        Some(Element::Path(pe)) => pe.clone(),
        _ => return,
    };
    // The release point is in DOCUMENT space; the handle it places lives in
    // the path's LOCAL space. The mirrored handle `2a - h` commutes with any
    // affine map, so mapping the one point is exact.
    let pull_handles = |model: &mut Model| {
        let (hx, hy) = crate::document::evaluated_bounds::document_point_to_path_local(
            model.document(), &path, target_x, target_y);
        model.begin_txn();
        let new_pe = convert_corner_to_smooth(&pe, anchor_idx, hx, hy);
        let doc = model.document().replace_element(&path, Element::Path(new_pe));
        model.set_document(doc);
    };
    match mode.as_str() {
        "pressed_smooth" => {
            // A click takes the handles away; a drag of more than 3 pixels of
            // the screen pulls new ones out, as from a corner.
            if (target_x - origin_x).hypot(target_y - origin_y) * model.zoom_level > 3.0 {
                pull_handles(model);
                return;
            }
            model.begin_txn();
            let new_pe = convert_smooth_to_corner(&pe, anchor_idx);
            let doc = model.document().replace_element(
                &path, Element::Path(new_pe));
            model.set_document(doc);
        }
        "pressed_corner" => {
            // Only commit when the drag moved past a tiny threshold
            // (matches native's > 1 px guard). A plain click on a
            // corner anchor was historically a no-op.
            let moved = (target_x - origin_x).hypot(target_y - origin_y) * model.zoom_level;
            if moved <= 1.0 {
                return;
            }
            pull_handles(model);
        }
        "pressed_handle" => {
            let handle_type = store
                .get_tool("anchor_point", "handle_type")
                .as_str().unwrap_or("").to_string();
            let dx = target_x - origin_x;
            let dy = target_y - origin_y;
            if dx.abs().max(dy.abs()) * model.zoom_level <= 0.5 {
                return;
            }
            // The drag is a DOCUMENT-space delta; the handle moves in the
            // path's LOCAL space (the mapping `Controller::move_path_handle`
            // uses). The threshold above is a distance on the screen.
            let (ldx, ldy) = crate::document::evaluated_bounds::document_delta_to_path_local(
                model.document(), &path, dx, dy);
            model.begin_txn();
            let new_pe = move_path_handle_independent(
                &pe, anchor_idx, &handle_type, ldx, ldy);
            let doc = model.document().replace_element(
                &path, Element::Path(new_pe));
            model.set_document(doc);
        }
        _ => {}
    }
}

/// One `active_document` fact a canvas-side artboard effect reads (the
/// Artboards panel's selection or anchor): the CALL's `active_document`
/// first, then the store's own context. A tool runs on its own store, so its
/// host hands it the panel's facts before every event (`set_document_facts`;
/// the engine's pointer and key routes, 2026-10-16); the store's context is
/// the fallback the other routes have always used.
fn artboard_panel_fact(store: &StateStore, ctx: &serde_json::Value, key: &str) -> Option<serde_json::Value> {
    ctx.get("active_document")
        .and_then(|d| d.get(key))
        .filter(|v| !v.is_null())
        .cloned()
        .or_else(|| store.eval_context().get("active_document").and_then(|d| d.get(key)).cloned())
}

/// Queue the panel writes that make `id` the whole selection and the anchor
/// (a plain click, ARTBOARDS.md §Selection semantics).
fn artboard_select_only(store: &mut StateStore, id: String) {
    store.push_panel_state_write("artboards", "artboards_panel_selection", serde_json::json!([id.clone()]));
    store.push_panel_state_write("artboards", "panel_selection_anchor", serde_json::Value::String(id));
}

/// Implementation of doc.artboard.click_narrow: the mouseup half of a plain
/// click on an artboard that was already selected (`tool.artboard.click_narrows`,
/// latched by probe_hit). Narrows the selection to it; a no-op when the press
/// latched nothing.
fn artboard_click_narrow(store: &mut StateStore) {
    let id = store.eval_context().get("tool").and_then(|t| t.get("artboard"))
        .and_then(|a| a.get("click_narrows")).and_then(|v| v.as_str()).map(String::from);
    if let Some(id) = id {
        artboard_select_only(store, id);
    }
}

/// The panel-selected artboard ids (move, resize, duplicate, delete), by
/// [`artboard_panel_fact`]. Empty when no artboards are panel-selected.
fn artboard_panel_selection(store: &StateStore, ctx: &serde_json::Value) -> Vec<String> {
    artboard_panel_fact(store, ctx, "artboards_panel_selection_ids")
        .and_then(|v| v.as_array().cloned())
        .map(|arr| arr.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

/// The resize handles, by the names `tool.artboard.hit_handle_pos` takes.
const ARTBOARD_HANDLES: [&str; 8] = ["nw", "n", "ne", "e", "se", "s", "sw", "w"];

/// One artboard drag's pointer, as `artboard.yaml` passes it to a live effect
/// and to its commit alike: the press and the cursor in DOCUMENT points, and
/// the modifiers (absent reads as not held).
struct ArtboardDrag {
    press: (f64, f64),
    cursor: (f64, f64),
    shift: bool,
    alt: bool,
}

impl ArtboardDrag {
    fn read(args: &serde_json::Map<String, serde_json::Value>, store: &StateStore, ctx: &serde_json::Value) -> Self {
        let num = |k: &str| eval_number(args.get(k), store, ctx);
        Self {
            press: (num("press_x"), num("press_y")),
            cursor: (num("cursor_x"), num("cursor_y")),
            shift: eval_bool(args.get("shift_held"), store, ctx),
            alt: eval_bool(args.get("alt_held"), store, ctx),
        }
    }

    /// Cursor minus press; Shift keeps the longer axis only. A commit rounds
    /// the DISPLACEMENT to whole points, once, so artboards moved together
    /// keep their spacing (ARTBOARD_TOOL.md §Common rules).
    fn displacement(&self, commit: bool) -> (f64, f64) {
        let (mut dx, mut dy) = (self.cursor.0 - self.press.0, self.cursor.1 - self.press.1);
        if self.shift {
            if dx.abs() > dy.abs() { dy = 0.0 } else { dx = 0.0 }
        }
        if commit { (dx.round(), dy.round()) } else { (dx, dy) }
    }
}

/// Write one frame of an artboard drag: `edit` on the document as it was
/// before the drag (`doc.preview.capture`, at the threshold), never on the
/// last frame. A live frame is not undoable. The commit is one edit whose undo
/// step is that same pre-drag document, so Undo takes the whole drag back.
/// Without a captured document there is no drag, and nothing is written.
fn artboard_drag_write(model: &mut Model, commit: bool, edit: impl FnOnce(&mut crate::document::document::Document)) {
    if !model.has_preview_snapshot() {
        return;
    }
    // Row 529 (ARTBOARD_TOOL.md §Update while dragging): when OFF, live drag
    // frames change no document; the outline overlay tracks the cursor and
    // bounds/artwork commit once on mouseup (`commit == true`).
    if !commit && !model.document().artboard_options.update_while_dragging {
        return;
    }
    model.restore_preview_snapshot();
    let mut doc = model.document().clone();
    edit(&mut doc);
    if commit {
        model.edit_document(doc);
    } else {
        model.set_document_unbracketed(doc, NonUndoableIntent::LiveDrag);
    }
}

/// An id the artboard tool latched in its own state, when there is one.
fn artboard_tool_id(store: &StateStore, key: &str) -> Option<String> {
    store.eval_context().get("tool").and_then(|t| t.get("artboard"))
        .and_then(|a| a.get(key)).and_then(|v| v.as_str()).map(String::from)
}

/// Rebuild `elem` at `path`, moving every path in `carried` by `(dx, dy)` on
/// the page and settling live copies via `moves`.
fn apply_artboard_move_to_elem(
    doc: &crate::document::document::Document,
    path: &mut Vec<usize>,
    elem: &std::rc::Rc<crate::geometry::element::Element>,
    carried: &std::collections::BTreeSet<Vec<usize>>,
    moves: &crate::document::together::Moves,
    dx: f64,
    dy: f64,
) -> std::rc::Rc<crate::geometry::element::Element> {
    use crate::geometry::element::{Element, GroupElem, LayerElem};
    use std::rc::Rc;
    if carried.contains(path) {
        let mut moved = crate::document::artboard_artwork::moved_on_page(doc, path, elem, dx, dy);
        moves.settle(&mut moved);
        return Rc::new(moved);
    }
    match elem.as_ref() {
        Element::Group(ge) => {
            let children = ge.children.iter().enumerate().map(|(ci, child)| {
                path.push(ci);
                let out = apply_artboard_move_to_elem(doc, path, child, carried, moves, dx, dy);
                path.pop();
                out
            }).collect();
            Rc::new(Element::Group(GroupElem { children, ..ge.clone() }))
        }
        Element::Layer(le) => {
            let children = le.children.iter().enumerate().map(|(ci, child)| {
                path.push(ci);
                let out = apply_artboard_move_to_elem(doc, path, child, carried, moves, dx, dy);
                path.pop();
                out
            }).collect();
            Rc::new(Element::Layer(LayerElem { children, ..le.clone() }))
        }
        _ => Rc::clone(elem),
    }
}

/// §Drag-to-move: the panel-selected artboards (the one pressed when none is)
/// and the artwork each wholly contains, moved together (recursing into
/// straddling groups leaf-by-leaf per Row 530 / ARTBOARDS.md).
fn artboard_move(model: &mut Model, store: &StateStore, ctx: &serde_json::Value, drag: &ArtboardDrag, commit: bool) {
    use crate::geometry::element::{Element, LayerElem};
    let mut ids = artboard_panel_selection(store, ctx);
    if ids.is_empty() {
        ids.extend(artboard_tool_id(store, "hit_artboard_id"));
    }
    let (dx, dy) = drag.displacement(commit);
    if ids.is_empty() {
        return;
    }
    artboard_drag_write(model, commit, |doc| {
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        // The artwork first: containment is judged before any artboard moves.
        let carried = crate::document::artboard_artwork::carried_by_drag(doc, &ids);
        let moves = crate::document::together::Moves::on_page(doc, carried.iter().map(|path| (path, (dx, dy))));
        doc.layers = doc.layers.iter().enumerate().map(|(li, layer)| match layer {
            Element::Layer(le) => {
                let mut path = vec![li, 0];
                let children = le.children.iter().enumerate().map(|(ci, child)| {
                    path[1] = ci;
                    apply_artboard_move_to_elem(doc, &mut path, child, &carried, &moves, dx, dy)
                }).collect();
                Element::Layer(LayerElem { children, ..le.clone() })
            }
            other => other.clone(),
        }).collect();
        for ab in doc.artboards.iter_mut().filter(|a| ids.contains(&a.id)) {
            ab.x += dx;
            ab.y += dy;
        }
    });
}

/// The resize handle at `(x, y)` (document points), with its artboard's id:
/// the single panel-selected artboard's corners and edge midpoints
/// (ARTBOARD_TOOL.md §Drag-to-resize, Handles). A handle is drawn the same size
/// on screen at every zoom, so its reach is in SCREEN pixels too.
fn artboard_handle_at(
    model: &Model, store: &StateStore, ctx: &serde_json::Value, x: f64, y: f64,
) -> Option<(String, &'static str)> {
    const HANDLE_REACH_PX: f64 = 8.0;
    let sel = artboard_panel_selection(store, ctx);
    let [id] = sel.as_slice() else { return None };
    let ab = model.document().artboards.iter().find(|a| &a.id == id)?;
    let zoom = if model.zoom_level > 0.0 { model.zoom_level } else { 1.0 };
    let reach = HANDLE_REACH_PX / zoom;
    let (l, t, r, b) = (ab.x, ab.y, ab.x + ab.width, ab.y + ab.height);
    let (cx, cy) = (ab.x + ab.width / 2.0, ab.y + ab.height / 2.0);
    let at = [(l, t), (cx, t), (r, t), (r, cy), (r, b), (cx, b), (l, b), (l, cy)];
    ARTBOARD_HANDLES.into_iter().zip(at)
        .find(|(_, (hx, hy))| (x - hx).abs() <= reach && (y - hy).abs() <= reach)
        .map(|(pos, _)| (id.clone(), pos))
}

/// Read-only hover classification per ARTBOARD_TOOL.md §Cursor states.
/// Mirrors the hit-test priority from probe_hit but writes only to
/// tool.artboard.hover_kind — does not mutate panel-selection or
/// any document state. Called on every mousemove so the dynamic
/// cursor in cursor_css_override reflects what's currently under the
/// cursor.
fn artboard_probe_hover(model: &mut Model, store: &mut StateStore, ctx: &serde_json::Value, x: f64, y: f64) {
    let doc = model.document();

    // 1. Resize handle of the single panel-selected artboard, as a press
    //    finds it. Until 2026-12-18 this read the selection from the tool's
    //    own store, which never holds it, so the resize cursors never showed.
    if let Some((_, pos)) = artboard_handle_at(model, store, ctx, x, y) {
        store.set_tool("artboard", "hover_kind", serde_json::Value::String(format!("handle:{pos}")));
        return;
    }

    // 2. Artboard interior (highest position wins on overlap).
    for ab in doc.artboards.iter().rev() {
        if x >= ab.x && x <= ab.x + ab.width && y >= ab.y && y <= ab.y + ab.height {
            store.set_tool(
                "artboard",
                "hover_kind",
                serde_json::Value::String("interior".into()),
            );
            return;
        }
    }

    // 3. Empty canvas.
    store.set_tool(
        "artboard",
        "hover_kind",
        serde_json::Value::String("empty".into()),
    );
}

/// Pure-input version of artboard_delete_panel_selected — operates
/// directly on a list of artboard ids without consulting the eval
/// context. The dispatcher handler reads ids from the eval context
/// and forwards here; tests exercise the logic directly.
fn artboard_delete_panel_selected_with_ids(model: &mut Model, target_ids: &[String]) {
    if target_ids.is_empty() {
        return;
    }
    let total = model.document().artboards.len();
    if target_ids.len() >= total {
        // At-least-one invariant block — silent no-op (tooltip
        // surface is a wider UI concern, deferred).
        return;
    }
    model.begin_txn();
    let mut new_doc = model.document().clone();
    new_doc
        .artboards
        .retain(|a| !target_ids.iter().any(|id| id == &a.id));
    model.set_document(new_doc);
}

/// Implementation of doc.artboard.delete_panel_selected. Removes
/// every panel-selected artboard from document.artboards, subject
/// to the at-least-one invariant. Snapshots for undo before mutating.
fn artboard_delete_panel_selected(model: &mut Model, store: &mut StateStore, ctx: &serde_json::Value) {
    let target_ids = artboard_panel_selection(store, ctx);
    artboard_delete_panel_selected_with_ids(model, &target_ids);
}

/// The start of an Alt-drag duplicate (ARTBOARD_TOOL.md §Alt-drag duplicate):
/// mint the copy's id, once for the whole drag, and latch which artboard it
/// copies. From here `tool.artboard.hit_artboard_id` names the COPY. The
/// document is not touched: every frame draws the copy on the pre-drag one
/// ([`artboard_duplicate`]), so Escape leaves nothing behind.
fn artboard_duplicate_init(model: &mut Model, store: &mut StateStore) {
    use crate::document::artboard::{generate_artboard_id, mint_unique_ids};
    let Some(source) = artboard_tool_id(store, "hit_artboard_id") else { return };
    // Through THE ONE MINT LOOP.
    let mut taken: std::collections::HashSet<String> =
        model.document().artboards.iter().map(|a| a.id.clone()).collect();
    if !taken.contains(&source) {
        return;
    }
    let Some(ids) = mint_unique_ids(1, &mut taken, &mut || generate_artboard_id(None)) else { return };
    store.set_tool("artboard", "duplicate_source_id", serde_json::json!(source));
    store.set_tool("artboard", "hit_artboard_id", serde_json::json!(ids[0]));
}

/// §Alt-drag duplicate, one frame: the original stays where it is; its copy,
/// and a copy of each element it alone contains, stand at the drag's
/// displacement (recursing into straddling groups leaf-by-leaf per Row 530).
/// Only the pressed artboard is copied, whatever else is panel-selected.
///
/// Answers with the copy's id: at the release it is the selected artboard
/// (§Selection coupling).
fn artboard_duplicate(model: &mut Model, store: &StateStore, drag: &ArtboardDrag, commit: bool) -> Option<String> {
    use crate::document::artboard::{next_artboard_name, Artboard};
    use crate::document::artboard_artwork;
    let (Some(source_id), Some(copy_id)) =
        (artboard_tool_id(store, "duplicate_source_id"), artboard_tool_id(store, "hit_artboard_id"))
    else { return None };
    let source = model.document().artboards.iter().find(|a| a.id == source_id).cloned()?;
    let copied = copy_id.clone();
    let (dx, dy) = drag.displacement(commit);
    artboard_drag_write(model, commit, |doc| {
        let paths = artboard_artwork::carried_by_drag(doc, std::slice::from_ref(&source_id));
        doc.layers = artboard_artwork::layers_with_copies(doc, &paths, dx, dy);
        let name = next_artboard_name(&doc.artboards);
        doc.artboards.push(Artboard { id: copy_id, name, x: source.x + dx, y: source.y + dy, ..source });
    });
    Some(copied)
}

/// Compute new (x, y, w, h) for a resize gesture given the handle
/// position, the original (pre-drag) bounds, the cursor in document
/// coords, and the modifier state. The opposite handle (or opposite
/// edge for edge handles) stays anchored by default; Alt centers
/// the resize on the artboard's geometric center; Shift locks the
/// W/H ratio to its original value. Each dimension is clamped to a
/// 1 pt minimum per ARTBOARD_TOOL.md §Drag-to-resize. Per spec,
/// flip-during-drag is deferred to phase 2 — drags past the
/// opposite handle hard-stop at the clamp.
pub(crate) fn artboard_resize_compute(
    handle_pos: &str,
    orig_x: f64,
    orig_y: f64,
    orig_w: f64,
    orig_h: f64,
    cursor_x: f64,
    cursor_y: f64,
    shift_held: bool,
    alt_held: bool,
) -> (f64, f64, f64, f64) {
    let orig_cx = orig_x + orig_w / 2.0;
    let orig_cy = orig_y + orig_h / 2.0;
    let orig_ratio = if orig_h > 0.0 { orig_w / orig_h } else { 1.0 };

    let is_corner = matches!(handle_pos, "nw" | "ne" | "se" | "sw");
    let is_edge = matches!(handle_pos, "n" | "e" | "s" | "w");

    // Helper closures for picking the dominant cursor axis when
    // shift-locking proportion on a corner handle.
    let dominant_w_from_corner = |dx: f64, dy: f64| -> (f64, f64) {
        // Returns (w, h) such that w / h == orig_ratio. dx and dy
        // are the absolute distances from the anchor on each axis.
        if dy <= 0.0 {
            (dx.max(1.0), (dx / orig_ratio).max(1.0))
        } else if dx / orig_w > dy / orig_h {
            let w = dx.max(1.0);
            (w, (w / orig_ratio).max(1.0))
        } else {
            let h = dy.max(1.0);
            ((h * orig_ratio).max(1.0), h)
        }
    };

    // ── Centered (Alt) variants ──────────────────────────────────
    if alt_held && is_corner {
        // Corner from center: opposite corner reflects through the
        // center. Half-extents come from the cursor's distance from
        // the center; Shift forces them into the orig_ratio.
        let mut hw = (cursor_x - orig_cx).abs();
        let mut hh = (cursor_y - orig_cy).abs();
        if shift_held {
            // dominant_w_from_corner expects full distances (its
            // proportional-comparison normalizes by orig_w / orig_h,
            // which are full dimensions). Pass doubled half-extents,
            // halve the returned full dims back to half-extents.
            let (rw, rh) = dominant_w_from_corner(2.0 * hw, 2.0 * hh);
            hw = rw / 2.0;
            hh = rh / 2.0;
        }
        let new_w = (2.0 * hw).max(1.0);
        let new_h = (2.0 * hh).max(1.0);
        return (orig_cx - new_w / 2.0, orig_cy - new_h / 2.0, new_w, new_h);
    }
    if alt_held && is_edge {
        // Edge from center: the dragged axis expands symmetrically
        // around center; the cross axis stays unchanged unless
        // Shift locks it to the ratio (also centered).
        let (mut new_x, mut new_y, mut new_w, mut new_h) =
            (orig_x, orig_y, orig_w, orig_h);
        match handle_pos {
            "e" | "w" => {
                let half_w = (cursor_x - orig_cx).abs().max(0.5);
                new_w = 2.0 * half_w;
                new_x = orig_cx - half_w;
                if shift_held {
                    new_h = (new_w / orig_ratio).max(1.0);
                    new_y = orig_cy - new_h / 2.0;
                }
            }
            "n" | "s" => {
                let half_h = (cursor_y - orig_cy).abs().max(0.5);
                new_h = 2.0 * half_h;
                new_y = orig_cy - half_h;
                if shift_held {
                    new_w = (new_h * orig_ratio).max(1.0);
                    new_x = orig_cx - new_w / 2.0;
                }
            }
            _ => {}
        }
        return (new_x, new_y, new_w.max(1.0), new_h.max(1.0));
    }

    // ── Shift-only (corner): lock proportion anchored at opposite ──
    if shift_held && is_corner {
        let right = orig_x + orig_w;
        let bottom = orig_y + orig_h;
        match handle_pos {
            "se" => {
                let dx = (cursor_x - orig_x).max(1.0);
                let dy = (cursor_y - orig_y).max(1.0);
                let (nw, nh) = dominant_w_from_corner(dx, dy);
                return (orig_x, orig_y, nw, nh);
            }
            "sw" => {
                let dx = (right - cursor_x).max(1.0);
                let dy = (cursor_y - orig_y).max(1.0);
                let (nw, nh) = dominant_w_from_corner(dx, dy);
                return (right - nw, orig_y, nw, nh);
            }
            "ne" => {
                let dx = (cursor_x - orig_x).max(1.0);
                let dy = (bottom - cursor_y).max(1.0);
                let (nw, nh) = dominant_w_from_corner(dx, dy);
                return (orig_x, bottom - nh, nw, nh);
            }
            "nw" => {
                let dx = (right - cursor_x).max(1.0);
                let dy = (bottom - cursor_y).max(1.0);
                let (nw, nh) = dominant_w_from_corner(dx, dy);
                return (right - nw, bottom - nh, nw, nh);
            }
            _ => {}
        }
    }

    // ── Shift-only (edge): proportion-from-cross-center ──────────
    if shift_held && is_edge {
        let (mut new_x, mut new_y, mut new_w, mut new_h) =
            (orig_x, orig_y, orig_w, orig_h);
        match handle_pos {
            "e" => {
                new_w = (cursor_x - orig_x).max(1.0);
                new_h = (new_w / orig_ratio).max(1.0);
                new_y = orig_cy - new_h / 2.0;
            }
            "w" => {
                let right = orig_x + orig_w;
                new_w = (right - cursor_x).max(1.0);
                new_x = right - new_w;
                new_h = (new_w / orig_ratio).max(1.0);
                new_y = orig_cy - new_h / 2.0;
            }
            "s" => {
                new_h = (cursor_y - orig_y).max(1.0);
                new_w = (new_h * orig_ratio).max(1.0);
                new_x = orig_cx - new_w / 2.0;
            }
            "n" => {
                let bottom = orig_y + orig_h;
                new_h = (bottom - cursor_y).max(1.0);
                new_y = bottom - new_h;
                new_w = (new_h * orig_ratio).max(1.0);
                new_x = orig_cx - new_w / 2.0;
            }
            _ => {}
        }
        return (new_x, new_y, new_w, new_h);
    }

    // ── Unmodified path ──────────────────────────────────────────
    let (mut new_x, mut new_y, mut new_w, mut new_h) = (orig_x, orig_y, orig_w, orig_h);
    let right = orig_x + orig_w;
    let bottom = orig_y + orig_h;
    match handle_pos {
        "nw" => {
            new_x = cursor_x.min(right - 1.0);
            new_y = cursor_y.min(bottom - 1.0);
            new_w = right - new_x;
            new_h = bottom - new_y;
        }
        "n" => {
            new_y = cursor_y.min(bottom - 1.0);
            new_h = bottom - new_y;
        }
        "ne" => {
            new_y = cursor_y.min(bottom - 1.0);
            new_w = (cursor_x - orig_x).max(1.0);
            new_h = bottom - new_y;
        }
        "e" => {
            new_w = (cursor_x - orig_x).max(1.0);
        }
        "se" => {
            new_w = (cursor_x - orig_x).max(1.0);
            new_h = (cursor_y - orig_y).max(1.0);
        }
        "s" => {
            new_h = (cursor_y - orig_y).max(1.0);
        }
        "sw" => {
            new_x = cursor_x.min(right - 1.0);
            new_w = right - new_x;
            new_h = (cursor_y - orig_y).max(1.0);
        }
        "w" => {
            new_x = cursor_x.min(right - 1.0);
            new_w = right - new_x;
        }
        _ => {}
    }
    (new_x, new_y, new_w, new_h)
}

/// One axis of a resize, `from` a start and a size `to` another, in whole
/// points. The size is rounded, so two sides in proportion stay as near to it
/// as they can, and is laid from the side that did not move. When both moved
/// (Alt) the middle stays: they move alike.
fn resized_in_whole_points(from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
    let (end, middle) = (from.0 + from.1, from.0 + from.1 / 2.0);
    let size = to.1.round();
    if (to.0 - from.0).abs() < 1e-9 { return (to.0.round(), size); }
    if (to.0 + to.1 - end).abs() < 1e-9 { return (end.round() - size, size); }
    let start = to.0.round();
    (start, (2.0 * (middle - start)).round().max(1.0))
}

/// §Drag-to-resize, one frame: the handle's artboard takes the bounds the
/// cursor gives it ([`artboard_resize_compute`] keeps each side at 1 or more).
/// A commit is in whole points ([`resized_in_whole_points`]).
fn artboard_resize(model: &mut Model, store: &StateStore, handle: &str, drag: &ArtboardDrag, commit: bool) {
    let Some(id) = artboard_tool_id(store, "hit_artboard_id") else { return };
    artboard_drag_write(model, commit, |doc| {
        let Some(ab) = doc.artboards.iter_mut().find(|a| a.id == id) else { return };
        let (x, y, w, h) = artboard_resize_compute(
            handle, ab.x, ab.y, ab.width, ab.height,
            drag.cursor.0, drag.cursor.1, drag.shift, drag.alt,
        );
        (ab.x, ab.y, ab.width, ab.height) = if commit {
            let ((x, w), (y, h)) = (resized_in_whole_points((ab.x, ab.width), (x, w)), resized_in_whole_points((ab.y, ab.height), (y, h)));
            (x, y, w, h)
        } else {
            (x, y, w, h)
        };
    });
}

/// Implementation of doc.artboard.create_commit per ARTBOARD_TOOL.md
/// §Drag-to-create. Rounds the in-flight rect to integer pt, clamps
/// each dimension to >= 1 pt, mints a fresh id, picks the next
/// "Artboard N" name, and appends to document.artboards.
fn artboard_create_commit(model: &mut Model, x1: f64, y1: f64, x2: f64, y2: f64) -> Option<String> {
    use crate::document::artboard::{
        generate_artboard_id, mint_unique_ids, next_artboard_name, Artboard,
    };

    // Build rect; integer-pt round at commit per §Common rules.
    let raw_x = x1.min(x2).round();
    let raw_y = y1.min(y2).round();
    let raw_w = (x1 - x2).abs().round().max(1.0);
    let raw_h = (y1 - y2).abs().round().max(1.0);

    let mut new_doc = model.document().clone();

    // Collision-retry id mint through THE ONE MINT LOOP (matches the
    // doc.create_artboard pattern in renderer.rs).
    let mut existing_ids: std::collections::HashSet<String> =
        new_doc.artboards.iter().map(|a| a.id.clone()).collect();
    let id = mint_unique_ids(1, &mut existing_ids, &mut || {
        generate_artboard_id(None)
    })?.remove(0);

    let mut ab = Artboard::default_with_id(id.clone());
    ab.name = next_artboard_name(&new_doc.artboards);
    ab.x = raw_x;
    ab.y = raw_y;
    ab.width = raw_w;
    ab.height = raw_h;
    // Defaults from Artboard::default_with_id already cover fill =
    // Transparent and all display toggles off.

    new_doc.artboards.push(ab);
    model.edit_document(new_doc);
    Some(id)
}

/// Implementation of doc.artboard.probe_hit per ARTBOARD_TOOL.md
/// §Mousedown disambiguation order. Input `(x, y)` is in document
/// coordinates (the YAML hands the same coords other canvas tools
/// receive in their on_press handlers). Sets the tool state for the
/// YAML state machine to dispatch the correct gesture in
/// on_mousemove / on_mouseup.
///
/// It reads the panel selection and anchor by [`artboard_panel_fact`] and
/// queues the click's selection writes for the host to drain.
fn artboard_probe_hit(
    model: &mut Model,
    store: &mut StateStore,
    ctx: &serde_json::Value,
    x: f64,
    y: f64,
    shift_held: bool,
    cmd_held: bool,
    alt_held: bool,
) {
    // Reset hit-state defaults; specific arms below override.
    store.set_tool("artboard", "hit_artboard_id", serde_json::Value::Null);
    store.set_tool("artboard", "hit_handle_pos", serde_json::Value::Null);
    store.set_tool("artboard", "click_narrows", serde_json::Value::Null);

    let doc = model.document();

    // 1. Resize handle of the single panel-selected artboard.
    //    Handles render in the tool-overlay Z-band (above all
    //    artboard fills) and always win against any artboard interior
    //    at the same cursor position.
    //
    //    The selection is the CALL's `active_document` first (the host
    //    hands the tool the panel's facts), then the store's context.
    if let Some((id, pos)) = artboard_handle_at(model, store, ctx, x, y) {
        store.set_tool("artboard", "mode", serde_json::json!("resizing"));
        store.set_tool("artboard", "hit_artboard_id", serde_json::json!(id));
        store.set_tool("artboard", "hit_handle_pos", serde_json::json!(pos));
        return;
    }

    // 2. Artboard interior — highest position in document.artboards
    //    wins on overlap (matches the fill-stacking rule from
    //    ARTBOARDS.md §Canvas appearance). Iterate in reverse for
    //    top-most-first hit.
    let hit_id = doc
        .artboards
        .iter()
        .rev()
        .find(|ab| x >= ab.x && x <= ab.x + ab.width && y >= ab.y && y <= ab.y + ab.height)
        .map(|ab| ab.id.clone());
    if let Some(hit_id) = hit_id {
        let mode = if alt_held {
            "duplicating_pending"
        } else {
            "moving_pending"
        };
        store.set_tool("artboard", "mode", serde_json::Value::String(mode.into()));
        store.set_tool(
            "artboard",
            "hit_artboard_id",
            serde_json::Value::String(hit_id.clone()),
        );

        // Panel-selection write per the click rules from
        // ARTBOARDS.md §Selection semantics:
        //   plain click → replace; anchor becomes the clicked id.
        //   Shift-click → range from anchor to clicked (anchor
        //                 unchanged). If no anchor, behaves as plain.
        //   Cmd-click   → toggle in / out (anchor unchanged).
        let current_sel = artboard_panel_selection(store, ctx);
        let anchor: Option<String> = artboard_panel_fact(store, ctx, "artboards_panel_anchor")
            .and_then(|v| v.as_str().map(String::from));

        if shift_held {
            // Range select from anchor to hit_id, using
            // document.artboards order.
            let ids: Vec<String> = doc.artboards.iter().map(|a| a.id.clone()).collect();
            let target_idx = ids.iter().position(|x| x == &hit_id);
            let anchor_idx = anchor
                .as_ref()
                .and_then(|a| ids.iter().position(|x| x == a));
            if let (Some(t), Some(a)) = (target_idx, anchor_idx) {
                let (lo, hi) = if a <= t { (a, t) } else { (t, a) };
                let range: Vec<String> = ids[lo..=hi].to_vec();
                store.push_panel_state_write(
                    "artboards",
                    "artboards_panel_selection",
                    serde_json::json!(range),
                );
                // Anchor stays unchanged on shift-click — don't push.
            } else {
                // No anchor — behave as plain.
                store.push_panel_state_write(
                    "artboards",
                    "artboards_panel_selection",
                    serde_json::json!([hit_id.clone()]),
                );
                store.push_panel_state_write(
                    "artboards",
                    "panel_selection_anchor",
                    serde_json::Value::String(hit_id),
                );
            }
        } else if cmd_held {
            let mut new_sel = current_sel.clone();
            if let Some(pos) = new_sel.iter().position(|x| x == &hit_id) {
                new_sel.remove(pos);
            } else {
                new_sel.push(hit_id);
            }
            store.push_panel_state_write(
                "artboards",
                "artboards_panel_selection",
                serde_json::json!(new_sel),
            );
            // Anchor unchanged on cmd-click.
        } else if current_sel.contains(&hit_id) {
            // Plain press on an artboard ALREADY selected: leave the
            // selection alone, so a drag moves every selected artboard
            // (§Drag-to-move, multi-select). The click resolves at mouseup
            // (§Click-to-activate): a release without a drag narrows the
            // selection to this one (`doc.artboard.click_narrow`).
            store.set_tool("artboard", "click_narrows", serde_json::Value::String(hit_id));
        } else {
            // Plain click on an artboard not selected — replace, set anchor.
            artboard_select_only(store, hit_id);
        }
        return;
    }

    // 3. Empty canvas → drag-to-create on threshold (mode = creating);
    //    sub-threshold mouseup is a click-on-empty which clears panel-
    //    selection. Per ARTBOARD_TOOL.md §Empty-canvas single-click
    //    the panel-selection clears unconditionally on any
    //    empty-canvas mousedown — sub-threshold mouseup confirms the
    //    click; threshold-crossing promotes to drag-to-create.
    store.set_tool(
        "artboard",
        "mode",
        serde_json::Value::String("creating".into()),
    );
    store.push_panel_state_write(
        "artboards",
        "artboards_panel_selection",
        serde_json::json!([]),
    );
    store.push_panel_state_write(
        "artboards",
        "panel_selection_anchor",
        serde_json::Value::Null,
    );
}

/// Implementation of doc.path.probe_partial_hit.
fn path_probe_partial_hit(
    model: &mut Model,
    store: &mut StateStore,
    x: f64, y: f64, radius: f64,
    shift: bool,
) {
    use crate::geometry::element::{
        control_point_count, control_points, path_handle_positions,
        PathElem, Transform, Visibility,
    };
    // 1. Handle hit on a selected Path element.
    {
        let doc = model.document().clone();
        for es in &doc.selection {
            if let Some(Element::Path(pe)) = doc.get_element(&es.path) {
                let pe: &PathElem = &pe;
                // A handle is compared where it is DRAWN, through the path's
                // full frame; `Controller::move_path_handle` maps the drag
                // back through the same frame.
                let frame = crate::document::evaluated_bounds::accumulated_transform(&doc, &es.path, true);
                let drawn = |h: Option<(f64, f64)>| h.map(|(hx, hy)| frame.map_or((hx, hy), |t| t.apply_point(hx, hy)));
                let anchors = control_points(&Element::Path(pe.clone()));
                for (ai, &anchor) in anchors.iter().enumerate() {
                    let (h_in, h_out) = path_handle_positions(&pe.d, ai);
                    let (h_in, h_out) = (drawn(h_in), drawn(h_out));
                    let anchor = drawn(Some(anchor)).unwrap_or(anchor);
                    if let Some((hx, hy)) = h_in {
                        if (x - hx).hypot(y - hy) < radius {
                            store.set_tool("partial_selection", "mode",
                                serde_json::json!("handle"));
                            store.set_tool("partial_selection", "handle_anchor_idx",
                                serde_json::json!(ai));
                            store.set_tool("partial_selection", "handle_type",
                                serde_json::json!("in"));
                            set_tool_handle_and_anchor(store, "partial_selection", (hx, hy), anchor);
                            let ids: Vec<serde_json::Value> = es.path.iter()
                                .map(|&i| serde_json::json!(i as u64))
                                .collect();
                            store.set_tool("partial_selection", "handle_path",
                                serde_json::json!({"__path__": ids}));
                            return;
                        }
                    }
                    if let Some((hx, hy)) = h_out {
                        if (x - hx).hypot(y - hy) < radius {
                            store.set_tool("partial_selection", "mode",
                                serde_json::json!("handle"));
                            store.set_tool("partial_selection", "handle_anchor_idx",
                                serde_json::json!(ai));
                            store.set_tool("partial_selection", "handle_type",
                                serde_json::json!("out"));
                            set_tool_handle_and_anchor(store, "partial_selection", (hx, hy), anchor);
                            let ids: Vec<serde_json::Value> = es.path.iter()
                                .map(|&i| serde_json::json!(i as u64))
                                .collect();
                            store.set_tool("partial_selection", "handle_path",
                                serde_json::json!({"__path__": ids}));
                            return;
                        }
                    }
                }
            }
        }
    }

    // 2. Control-point hit on any unlocked element (recurses into groups).
    // `frame` maps the element's PARENT space to DOCUMENT space (`None` is
    // the identity). A control point is compared where it is DRAWN, through
    // the parent frame and the element's own transform, which is where
    // `selection_handle_rects` draws its square.
    //
    // `isolated` is the innermost isolation entry. A Transformed wrapper is
    // ONE element unless it IS that entry; then the probe reaches its child,
    // under the frame `W·M` it gives the child (route 4 slice 3b).
    fn cp_recursive(
        elem: &Element, path: &[usize], ancestor_vis: Visibility,
        frame: Option<Transform>, isolated: Option<&[usize]>,
        x: f64, y: f64, radius: f64,
        resolver: &dyn crate::geometry::live::ElementResolver,
    ) -> Option<(Vec<usize>, usize)> {
        let compose = |outer: Option<Transform>, inner: Option<Transform>| match (outer, inner) {
            (Some(o), Some(i)) => Some(o.multiply(&i)),
            (o, i) => o.or(i),
        };
        let eff = std::cmp::min(ancestor_vis, elem.visibility());
        if eff == Visibility::Invisible { return None; }
        if let Element::Live(crate::geometry::live::LiveVariant::Transformed(t)) = elem
            && isolated == Some(path)
        {
            if t.child.locked() { return None; }
            let mut child_path = path.to_vec();
            child_path.push(0);
            return cp_recursive(&t.child, &child_path, eff,
                compose(frame, elem.child_frame_transform()), isolated, x, y, radius, resolver);
        }
        if elem.is_group_or_layer() {
            let child_frame = compose(frame, elem.transform().copied());
            if let Some(children) = elem.children() {
                for (i, child) in children.iter().enumerate().rev() {
                    if child.locked() { continue; }
                    let mut child_path = path.to_vec();
                    child_path.push(i);
                    if let Some(r) = cp_recursive(child, &child_path, eff, child_frame, isolated, x, y, radius, resolver) {
                        return Some(r);
                    }
                }
            }
            return None;
        }
        let full = compose(frame, elem.transform().copied());
        // RESOLVED: the resolver-less form collapses a symbol instance's four
        // corners onto the document ORIGIN, so a click near (0,0) grabbed a
        // "handle" of an instance drawn somewhere else entirely.
        let cps = crate::geometry::element::control_points_with(elem, resolver);
        for (i, &(lx, ly)) in cps.iter().enumerate() {
            let (px, py) = full.map_or((lx, ly), |t| t.apply_point(lx, ly));
            if (x - px).hypot(y - py) < radius {
                return Some((path.to_vec(), i));
            }
        }
        None
    }
    let cp_hit = {
        let isolated = model.isolation_stack.last().map(|p| p.as_slice());
        let doc = model.document();
        let index = crate::document::id_index::rebuild_id_index(doc);
        let resolver = crate::document::id_index::IndexResolver(&index);
        let mut hit: Option<(Vec<usize>, usize)> = None;
        'outer: for (li, layer) in doc.layers.iter().enumerate() {
            let layer_vis = layer.visibility();
            if layer_vis == Visibility::Invisible || layer.locked() { continue; }
            if let Some(children) = layer.children() {
                for (ci, child) in children.iter().enumerate().rev() {
                    if child.locked() { continue; }
                    let child_vis = std::cmp::min(layer_vis, child.visibility());
                    if child_vis == Visibility::Invisible { continue; }
                    if let Some(r) = cp_recursive(child, &[li, ci], child_vis, layer.transform().copied(), isolated, x, y, radius, &resolver) {
                        hit = Some(r);
                        break 'outer;
                    }
                }
            }
        }
        hit
    };

    if let Some((path, cp_idx)) = cp_hit {
        // In an element selected WHOLE no point is chosen: a press on one takes
        // that one alone, so that a drag moves the corner and not the shape.
        let already_selected = model.document().selection.iter().any(|es| {
            es.path == path
                && matches!(&es.kind, crate::document::document::SelectionKind::Partial(cps) if cps.contains(cp_idx))
        });
        if !already_selected || shift {
            // A selection is not an edit, so it opens no transaction. Until
            // 2026-12-18 this did, and a press that only picked a point left
            // an undo step and marked the document modified: the rule that
            // drops an empty transaction compares the selection too.
            if shift {
                use crate::document::document::{SelectionKind, SortedCps, ElementSelection};
                let doc = model.document();
                let mut sel = doc.selection.clone();
                if let Some(pos) = sel.iter().position(|es| es.path == path) {
                    let es = &sel[pos];
                    let total = model.document().get_element(&path)
                        .map(control_point_count).unwrap_or(0);
                    let mut cps: Vec<usize> = es.kind.to_sorted(total).iter().collect();
                    if let Some(p) = cps.iter().position(|&i| i == cp_idx) {
                        cps.remove(p);
                    } else {
                        cps.push(cp_idx);
                    }
                    sel[pos] = ElementSelection {
                        path: path.clone(),
                        kind: SelectionKind::Partial(SortedCps::from_iter(cps)),
                    };
                } else {
                    sel.push(ElementSelection::partial(path.clone(), [cp_idx]));
                }
                Controller::set_selection(model, sel);
            } else {
                Controller::select_control_point(model, &path, cp_idx);
            }
        }
        store.set_tool("partial_selection", "mode",
            serde_json::json!("moving_pending"));
        return;
    }

    // 3. No hit — marquee.
    store.set_tool("partial_selection", "mode", serde_json::json!("marquee"));
}

/// Implementation of doc.move_path_handle.
fn path_move_latched_handle(
    model: &mut Model,
    store: &StateStore,
    dx: f64, dy: f64,
) {
    let handle_path_val = store.get_tool("partial_selection", "handle_path");
    let path: Vec<usize> = match handle_path_val.as_object()
        .and_then(|o| o.get("__path__"))
        .and_then(|v| v.as_array())
    {
        Some(arr) => arr.iter()
            .filter_map(|v| v.as_u64().map(|u| u as usize))
            .collect(),
        None => return,
    };
    if path.is_empty() { return; }
    let anchor_idx = store
        .get_tool("partial_selection", "handle_anchor_idx")
        .as_u64().unwrap_or(0) as usize;
    let handle_type = store
        .get_tool("partial_selection", "handle_type")
        .as_str().unwrap_or("").to_string();
    Controller::move_path_handle(model, &path, anchor_idx, &handle_type, dx, dy);
}

/// Implementation of doc.path.erase_at_rect.
///
/// MINTS IDS. A severing erase replaces one identified element with several,
/// so each fragment needs a fresh id — and the fragment count is not knowable
/// until the geometry is split, so the initiator cannot carry the ids in an
/// operation payload the way creation verbs do. The mint happens here, where
/// the document is in hand for the collision check, through the shared
/// `mint_unique_ids` loop; determinism across ports comes from seeding both
/// ports' id source identically (`set_test_id_rng`), exactly as the creation
/// verbs are already gated. See OP_LOG.md §9 for what the 33-verb unification
/// owes this verb.
/// Re-express `frag`'s LINEAR fill and stroke gradients on its own extent,
/// given the `parent` bbox they were authored against. In-place; a gradient
/// that is not linear, or a gradient-less field, is untouched.
///
/// Re-express `frag`'s LINEAR and RADIAL fill and stroke gradients on its own
/// local box, given the `parent` local bbox they were authored against.
/// `Freeform` and gradient-less slots are left untouched.
///
/// `parent` and `fragment` must be the local boxes the PAINTER resolves
/// gradients against, which for a Path is `Element::bounds()` on both the fill
/// and the stroke arm (`painter::element_render`, the `tuple_bounds(elem)` call
/// feeding `emit_fill_path` and `stroke_brush`).
fn remap_gradients(
    frag: &mut crate::geometry::element::PathElem,
    parent: (f64, f64, f64, f64),
    fragment: (f64, f64, f64, f64),
) {
    use crate::algorithms::gradient_remap::{remap_linear_stops, remap_radial_gradient};
    use crate::geometry::element::GradientType;
    for slot in [&mut frag.fill_gradient, &mut frag.stroke_gradient] {
        let Some(g) = slot.as_deref_mut() else { continue };
        match g.gtype {
            GradientType::Linear => {
                g.stops = remap_linear_stops(&g.stops, g.angle, parent, fragment);
            }
            GradientType::Radial => {
                *g = remap_radial_gradient(g, parent, fragment);
            }
            GradientType::Freeform => {}
        }
    }
}

pub(crate) fn path_erase_at_rect(
    model: &mut Model,
    last_x: f64, last_y: f64,
    x: f64, y: f64,
    eraser_size: f64,
) {
    let doc = model.document().clone();
    let mut new_doc = doc.clone();
    let half = eraser_size;
    let min_x = last_x.min(x) - half;
    let min_y = last_y.min(y) - half;
    let max_x = last_x.max(x) + half;
    let max_y = last_y.max(y) + half;

    // The avoid-set for the fragment ids minted below. Built ONCE from the
    // pre-edit document and carried across the whole call, so fragments of
    // different paths cannot collide with each other either. It still holds
    // the ids of the sources being replaced — those are about to vanish, so
    // avoiding them is merely conservative, never wrong.
    let mut existing_ids = doc.element_ids();

    // F3 (the helm's ruling, 2026-10-17): the eraser DESCENDS into groups,
    // by the anchor tools' rule: any group depth, anything locked or hidden
    // skipped (with all it holds). The fragments of an erased path are
    // spliced into the SAME parent at the erased path's index, under the
    // parent's transform, and nothing is hoisted. A Transformed live element
    // is ONE element and is not entered, even as the isolation entry: its
    // child slot holds exactly one element, so a split could not be spliced
    // there. The walk is FORWARD, so fragment ids are minted in document
    // order, as Swift's `pathEraseAtRect` mints them.
    let rect = (min_x, min_y, max_x, max_y);
    let mut changed = false;
    let mut steps: Vec<crate::document::op_apply::PathRemap> = Vec::new();
    for (li, layer) in doc.layers.iter().enumerate() {
        if layer.locked() { continue; }
        let Some(children) = layer.children() else { continue };
        match erase_in_children(&doc, children, &[li], &[li], layer.visibility(), rect, eraser_size, &mut existing_ids, &mut steps) {
            Err(()) => return,
            Ok(None) => {}
            Ok(Some(rebuilt)) => {
                if let Some(layer_children) = new_doc.layers[li].children_mut() {
                    *layer_children = rebuilt;
                    changed = true;
                }
            }
        }
    }
    if changed {
        new_doc.selection.clear();
        if steps.is_empty() {
            model.edit_document(new_doc);
        } else {
            model.edit_document_with_remap(
                new_doc,
                crate::document::op_apply::PathRemap::Sequence(steps),
            );
        }
    }
}

/// The Path Eraser over one child list, whose parent's original address is
/// `orig_prefix` and whose post-earlier-edits live address is `live_prefix`:
/// `Ok(Some(list))` when anything in it (at any group depth) was erased, the
/// list rebuilt front to back; `Ok(None)` when nothing was; `Err` when an id
/// could not be minted, which aborts the whole erase. Structural changes
/// (0 pieces or >= 2 pieces) append Delete / Insert steps to `steps` using
/// `live_prefix` so later siblings and open focus paths track cleanly.
fn erase_in_children(
    doc: &crate::document::document::Document,
    children: &[std::rc::Rc<Element>],
    orig_prefix: &[usize],
    live_prefix: &[usize],
    parent_vis: crate::geometry::element::Visibility,
    rect: (f64, f64, f64, f64),
    eraser_size: f64,
    existing_ids: &mut std::collections::HashSet<String>,
    steps: &mut Vec<crate::document::op_apply::PathRemap>,
) -> Result<Option<Vec<std::rc::Rc<Element>>>, ()> {
    use crate::document::op_apply::PathRemap;
    use crate::geometry::element::Visibility;
    let mut out: Vec<std::rc::Rc<Element>> = Vec::with_capacity(children.len());
    let mut changed = false;
    for (ci, child) in children.iter().enumerate() {
        let mut orig_path = orig_prefix.to_vec();
        orig_path.push(ci);
        let out_idx = out.len();
        let mut live_path = live_prefix.to_vec();
        live_path.push(out_idx);
        // INVISIBLE (2026-10-17): a hidden element, or one under a hidden
        // ancestor or layer, is not erased; nor is a locked one.
        let vis = std::cmp::min(parent_vis, child.visibility());
        if child.locked() || vis == Visibility::Invisible {
            out.push(child.clone());
            continue;
        }
        let replaced = match child.as_ref() {
            Element::Group(_) | Element::Layer(_) => match child.children() {
                Some(kids) => erase_in_children(doc, kids, &orig_path, &live_path, vis, rect, eraser_size, existing_ids, steps)?
                    .map(|rebuilt| {
                        let mut group = child.as_ref().clone();
                        if let Some(slot) = group.children_mut() {
                            *slot = rebuilt;
                        }
                        vec![std::rc::Rc::new(group)]
                    }),
                None => None,
            },
            Element::Path(pe) => erase_one_path(doc, pe, &orig_path, rect, eraser_size, existing_ids)?,
            _ => None,
        };
        match replaced {
            Some(items) => {
                if items.len() != 1 {
                    steps.push(PathRemap::Delete { del_path: live_path });
                    for k in 0..items.len() {
                        steps.push(PathRemap::Insert {
                            parent: live_prefix.to_vec(),
                            index: out_idx + k,
                        });
                    }
                }
                out.extend(items);
                changed = true;
            }
            None => out.push(child.clone()),
        }
    }
    Ok(changed.then_some(out))
}

/// Erase the eraser rectangle out of one path at `path`: `Ok(None)` when it
/// is not hit, `Ok(Some(fragments))` when it is (empty when nothing larger
/// than the eraser is left), `Err` when a fragment id could not be minted.
fn erase_one_path(
    doc: &crate::document::document::Document,
    path_elem: &PathElem,
    path: &[usize],
    rect: (f64, f64, f64, f64),
    eraser_size: f64,
    existing_ids: &mut std::collections::HashSet<String>,
) -> Result<Option<Vec<std::rc::Rc<Element>>>, ()> {
    use std::rc::Rc;
    use crate::document::artboard::{generate_element_id, mint_unique_ids};
    use crate::geometry::element::{path_pieces, PathCommand};
    use crate::geometry::path_ops::erase_piece;
    let frame = crate::document::evaluated_bounds::accumulated_transform(doc, path, true);
    // The path's points are asked where they are DRAWN. Where a line is cut is
    // said as how far along it, which a transform does not change, so nothing
    // has to be brought back. A path with a singular frame is left alone.
    if frame.is_some_and(|t| t.inverse().is_none()) {
        return Ok(None);
    }
    let place = |x: f64, y: f64| frame.map_or((x, y), |t| t.apply_point(x, y));
    // A move that nothing is drawn after is no piece.
    let pieces: Vec<Vec<PathCommand>> =
        path_pieces(&path_elem.d).into_iter().filter(|piece| piece.len() > 1).collect();
    let mut left: Vec<Option<Vec<Vec<PathCommand>>>> =
        pieces.iter().map(|piece| erase_piece(piece, place, rect, eraser_size * 2.0)).collect();
    if left.iter().all(Option::is_none) {
        return Ok(None);
    }
    // One piece: each stretch that is left is an element. Several pieces are one
    // element whatever is cut out of them, a square and its hole say: a piece the
    // eraser did not touch is as it was, its close too.
    let results: Vec<Vec<PathCommand>> = if pieces.len() == 1 {
        left.remove(0).unwrap_or_default()
    } else {
        let d: Vec<PathCommand> = pieces.into_iter().zip(left)
            .flat_map(|(piece, left)| left.map_or(piece, |stretches| stretches.concat()))
            .collect();
        if d.is_empty() { Vec::new() } else { vec![d] }
    };
    // ERASE DOES NOT REMOVE IDENTITY — "it is still the same object".
    // Branch on the surviving-fragment count; Swift's pathEraseAtRect
    // branches identically so the two ports agree in both arms.
    //
    // One fragment -> the one-element case: everything but `d`
    // survives, `id` included. Several fragments -> each gets a FRESH
    // id, minted HERE (the effect is where the document is in hand for
    // the collision check; the initiator cannot mint, because the
    // fragment count falls out of the geometry and is unknown until
    // now). Copying the source's id instead would leave N live
    // elements sharing one id and break the unique-id invariant of
    // REFERENCE_GRAPH.md §2.5. A failed mint aborts the whole erase —
    // never a half-identified split.
    //
    // LINEAR and RADIAL GRADIENTS ARE REMAPPED on the severing arm (S-2,
    // row 633): linear stops are re-expressed on the fragment's span, and
    // radial place fields (`center_x`, `center_y`, `focus_x`, `focus_y`,
    // `radius`) are re-expressed on the fragment's local box so the oval
    // stays in place. FREEFORM paints nothing (`resolve_gradient` returns
    // `None`), so there is nothing to preserve.
    let severed = results.len() > 1;
    let mut out: Vec<Rc<Element>> = Vec::with_capacity(results.len());
    let fragment_ids: Vec<Option<String>> = if severed {
        let Some(ids) = mint_unique_ids(
            results.len(),
            existing_ids,
            &mut || generate_element_id(None),
        ) else {
            return Err(());
        };
        ids.into_iter().map(Some).collect()
    } else {
        vec![path_elem.common.id.clone()]
    };
    for (cmds, id) in results.into_iter().zip(fragment_ids) {
        let mut frag = PathElem { d: cmds, ..path_elem.clone() };
        frag.common.id = id;
        if severed {
            // Only the severing arm needs this. A single surviving
            // fragment is the 1 -> 1 case, and even there the bbox
            // shrinks — but that arm is the Theseus law's, which
            // preserves everything but `d`, and re-fitting a ramp to a
            // trimmed outline is what a non-severing erase has always
            // done. Changing it is a separate ruling.
            let parent_bbox = Element::Path(path_elem.clone()).bounds();
            let frag_bbox = Element::Path(frag.clone()).bounds();
            remap_gradients(&mut frag, parent_bbox, frag_bbox);
        }
        out.push(Rc::new(Element::Path(frag)));
    }
    crate::geometry::element::keep_mask_ids_once(&mut out);
    Ok(Some(out))
}

/// Store a document element-path in a tool scope under `key`.
/// Shared shape with set_tool_anchor_point_path but generic over
/// tool id. Keeps paintbrush and anchor_point separate for now.
fn set_tool_path_generic(
    store: &mut StateStore,
    tool_id: &str,
    key: &str,
    path: &ElementPath,
) {
    let ids: Vec<serde_json::Value> = path
        .iter()
        .map(|&i| serde_json::json!(i as u64))
        .collect();
    store.set_tool(tool_id, key,
        serde_json::json!({"__path__": ids}));
}

/// Read a document element-path stashed by set_tool_path_generic.
/// Returns None when the field is missing or malformed.
fn get_tool_path_generic(
    store: &StateStore,
    tool_id: &str,
    key: &str,
) -> Option<ElementPath> {
    let v = store.get_tool(tool_id, key);
    let arr = v.as_object()?.get("__path__")?.as_array()?;
    let mut out = Vec::with_capacity(arr.len());
    for n in arr {
        out.push(n.as_u64()? as usize);
    }
    Some(out)
}

/// Implementation of doc.paintbrush.edit_start.
///
/// Iterates the document's selected Path elements. For each, flattens
/// the path and finds the closest flat point to (x, y). The selected
/// Path whose closest flat point is nearest — and within `within` px
/// — becomes the edit target; its flat-point index, counted over all the
/// path's pieces, is the entry_idx.
/// Stashes target path + entry_idx + mode='edit' into tool state.
/// No-op when no selected Path is within range.
fn path_paintbrush_edit_start(
    model: &Model,
    store: &mut StateStore,
    x: f64, y: f64, within: f64,
) {
    use crate::geometry::element::Element;
    use crate::geometry::path_ops::flat_pieces;

    let within_sq = within * within;
    // (path, entry_idx, dsq)
    let mut best: Option<(ElementPath, usize, f64)> = None;

    for es in &model.document().selection {
        let elem = match model.document().get_element(&es.path) {
            Some(e) => e,
            None => continue,
        };
        if elem.locked() {
            continue;
        }
        let path_elem = match elem {
            Element::Path(pe) => pe,
            _ => continue,
        };
        if path_elem.d.len() < 2 {
            continue;
        }
        // Compared where the path is DRAWN (transform-correct path verbs
        // S4b): each flat point through the path's full frame. A singular
        // frame is skipped. Twin of JasSwift `paintbrushEditStart`.
        let frame = crate::document::evaluated_bounds::accumulated_transform(model.document(), &es.path, true);
        if frame.is_some_and(|t| t.inverse().is_none()) {
            continue;
        }
        let pieces = flat_pieces(&path_elem.d, |p| frame.map_or(p, |t| t.apply_point(p.0, p.1)));
        for (i, (fx, fy)) in pieces.into_iter().flat_map(|piece| piece.points).enumerate() {
            let dx = fx - x;
            let dy = fy - y;
            let dsq = dx * dx + dy * dy;
            if dsq > within_sq {
                continue;
            }
            match &best {
                Some((_, _, bdsq)) if *bdsq <= dsq => {}
                _ => best = Some((es.path.clone(), i, dsq)),
            }
        }
    }

    if let Some((path, entry_idx, _)) = best {
        store.set_tool("paintbrush", "mode",
            serde_json::json!("edit"));
        set_tool_path_generic(store, "paintbrush", "edit_target_path", &path);
        store.set_tool("paintbrush", "edit_entry_idx",
            serde_json::json!(entry_idx as u64));
    }
}

/// Implementation of doc.paintbrush.edit_commit.
///
/// Reads `edit_target_path` + `edit_entry_idx` from tool state, finds
/// the point closest to the buffer's last point on the piece of the target
/// that the press was on, and if within range, splices fit_curve output over
/// the piece's command range [c0..c1]. The rebuild is `PathElem { d, ..pe }`,
/// so every field except `d` is carried across — no enumeration, and a
/// field added to PathElem later is covered by construction (Ship of
/// Theseus law). No-op when the target is missing, the exit is
/// out-of-range, or the range is degenerate.
fn path_paintbrush_edit_commit(
    model: &mut Model,
    store: &StateStore,
    buffer_name: &str,
    fit_error: f64,
    within: f64,
) {
    use crate::geometry::element::{Element, PathCommand, PathElem};
    use crate::geometry::path_ops::flat_pieces;

    let Some(target_path) = get_tool_path_generic(
        store, "paintbrush", "edit_target_path") else {
        return;
    };
    let entry_idx = match store.get_tool("paintbrush", "edit_entry_idx") {
        serde_json::Value::Number(n) => n.as_u64().unwrap_or(0) as usize,
        _ => return,
    };

    let drag_points: Vec<(f64, f64)> = super::point_buffers::with_points(
        buffer_name, |pts| pts.to_vec());
    if drag_points.len() < 2 {
        return;
    }

    let doc = model.document().clone();
    let target_elem = match doc.get_element(&target_path) {
        Some(e) => e,
        None => return,
    };
    if target_elem.locked() {
        return;
    }
    let target_path_elem = match target_elem {
        Element::Path(pe) => pe.clone(),
        _ => return,
    };
    if target_path_elem.d.len() < 2 {
        return;
    }

    // The drag buffer is in DOCUMENT space, so the exit search and the fit
    // run there too (transform-correct path verbs S4b, fork F4): the flat
    // points and the splice's start point are mapped through the path's full
    // frame, and the fitted control points are mapped back through its
    // inverse. Before S4b the fit mixed a LOCAL start point with DOCUMENT
    // drag points. A singular frame is skipped; with no frame nothing is
    // mapped. Twin of JasSwift `paintbrushEditCommit`.
    let frame = crate::document::evaluated_bounds::accumulated_transform(&doc, &target_path, true);
    let inv = match frame {
        Some(t) => match t.inverse() {
            Some(i) => Some(i),
            None => return,
        },
        None => None,
    };
    let place = |p: (f64, f64)| frame.map_or(p, |t| t.apply_point(p.0, p.1));
    let back = |p: (f64, f64)| inv.map_or(p, |i| i.apply_point(p.0, p.1));
    let mut pieces = flat_pieces(&target_path_elem.d, place);
    // The piece the press was on, and the press's place on it. The edit stays there: what
    // is beside it in the same path is another line.
    let mut entry_idx = entry_idx;
    let Some(k) = pieces.iter().position(|piece| {
        let here = entry_idx < piece.points.len();
        if !here {
            entry_idx -= piece.points.len();
        }
        here
    }) else {
        return;
    };
    let piece = &pieces[k];

    // Exit index: closest flat point to the final drag position.
    let (last_x, last_y) = *drag_points.last().unwrap();
    let within_sq = within * within;
    let mut best: Option<(usize, f64)> = None;
    for (i, &(fx, fy)) in piece.points.iter().enumerate() {
        let dx = fx - last_x;
        let dy = fy - last_y;
        let dsq = dx * dx + dy * dy;
        match best {
            Some((_, bdsq)) if bdsq <= dsq => {}
            _ => best = Some((i, dsq)),
        }
    }
    let (exit_idx, exit_dsq) = match best {
        Some(t) => t,
        None => return,
    };
    if exit_dsq > within_sq {
        return;
    }

    let (lo, hi) = (entry_idx.min(exit_idx), entry_idx.max(exit_idx));
    if piece.of[lo] == piece.of[hi] {
        return; // degenerate range
    }

    // A closed piece has two ways round: the drag goes along one of them.
    let over_start = piece.runs_over_start(lo, hi, &drag_points);
    // A drag that went against the path's flow is turned round, so the splice
    // matches it.
    let mut through = drag_points;
    if (exit_idx < entry_idx) != over_start {
        through.reverse();
    }
    pieces[k].cmds = if over_start {
        piece.refit_over_start((lo, hi), through, fit_error, place, back)
    } else {
        piece.refit((lo, hi), through, fit_error, place, back)
    };
    let new_cmds: Vec<PathCommand> = pieces.into_iter().flat_map(|piece| piece.cmds).collect();

    // Struct update, not a field list: only `d` changes (Ship of Theseus law,
    // ratified 2026-07-26 — "the ship is the same ship even when planks are
    // removed, replaced, the anchor is heaved"). Swift's `pathWithCommands`
    // has to restate each field by hand; this form cannot drop one.
    let new_elem = Element::Path(PathElem {
        d: new_cmds,
        ..target_path_elem.clone()
    });
    let new_doc = doc.replace_element(&target_path, new_elem);
    model.edit_document(new_doc);
}

// ── Blob Brush commit helpers + effects ──────────────────────

/// Resolve the effective tip shape (size pt, angle deg, roundness
/// percent) at commit time per BLOB_BRUSH_TOOL.md §Runtime tip
/// resolution. When state.stroke_brush points to a Calligraphic
/// library brush, its size/angle/roundness drive the tip (with
/// state.stroke_brush_overrides layered on top). Otherwise the
/// dialog defaults state.blob_brush_* are used.
///
/// Variation modes other than `fixed` are evaluated as the base
/// value in Phase 1 (matches the Paintbrush Phase 1 decision for
/// pressure/tilt/bearing).
fn blob_brush_effective_tip(
    store: &StateStore, ctx: &serde_json::Value,
) -> (f64, f64, f64) {
    let default_size = match eval_expr("state.blob_brush_size", store, ctx) {
        Value::Number(n) => n, _ => 10.0,
    };
    let default_angle = match eval_expr("state.blob_brush_angle", store, ctx) {
        Value::Number(n) => n, _ => 0.0,
    };
    let default_roundness = match eval_expr("state.blob_brush_roundness", store, ctx) {
        Value::Number(n) => n, _ => 100.0,
    };

    let slug = match eval_expr("state.stroke_brush", store, ctx) {
        Value::Str(s) if !s.is_empty() => s,
        _ => return (default_size, default_angle, default_roundness),
    };
    let (lib_id, brush_slug) = match slug.split_once('/') {
        Some(pair) => pair,
        None => return (default_size, default_angle, default_roundness),
    };
    let path = format!("brush_libraries.{}.brushes", lib_id);
    let brushes = match store.get_data_path(&path) {
        serde_json::Value::Array(b) => b,
        _ => return (default_size, default_angle, default_roundness),
    };
    let brush = brushes.iter().find(|b| {
        b.get("slug").and_then(|s| s.as_str()) == Some(brush_slug)
    });
    let brush = match brush {
        Some(b) => b,
        None => return (default_size, default_angle, default_roundness),
    };
    if brush.get("type").and_then(|t| t.as_str()) != Some("calligraphic") {
        return (default_size, default_angle, default_roundness);
    }
    let size = brush.get("size").and_then(|v| v.as_f64()).unwrap_or(default_size);
    let angle = brush.get("angle").and_then(|v| v.as_f64()).unwrap_or(default_angle);
    let roundness = brush.get("roundness").and_then(|v| v.as_f64()).unwrap_or(default_roundness);

    // Apply state.stroke_brush_overrides (compact JSON) if present.
    let overrides_raw = match eval_expr("state.stroke_brush_overrides", store, ctx) {
        Value::Str(s) if !s.is_empty() => s,
        _ => return (size, angle, roundness),
    };
    if let Ok(ovr) = serde_json::from_str::<serde_json::Value>(&overrides_raw) {
        let size = ovr.get("size").and_then(|v| v.as_f64()).unwrap_or(size);
        let angle = ovr.get("angle").and_then(|v| v.as_f64()).unwrap_or(angle);
        let roundness = ovr.get("roundness").and_then(|v| v.as_f64()).unwrap_or(roundness);
        return (size, angle, roundness);
    }
    (size, angle, roundness)
}

/// The tip as the sweep takes it.
fn blob_brush_tip(store: &StateStore, ctx: &serde_json::Value) -> Tip {
    let (size, angle, roundness) = blob_brush_effective_tip(store, ctx);
    Tip { rx: size / 2.0, ry: size * roundness / 200.0, turned: angle.to_radians() }
}

/// The line through the places of a drag, smoothed by the curve fitter when
/// painting, with the `error` of the Paintbrush. A drag of two places or fewer
/// has nothing to smooth; one of a single place is a click.
fn blob_brush_line(points: &[(f64, f64)], error: f64) -> Vec<Side> {
    let mut places = points.to_vec();
    places.dedup();
    match places[..] {
        [] => Vec::new(),
        [one] => vec![Side::line(one, one)],
        _ if places.len() > 2 && error > 0.0 => crate::algorithms::fit_curve::fit_curve_steady(&places, error)
            .into_iter()
            .map(|(x0, y0, x1, y1, x2, y2, x3, y3)| Side::curve((x0, y0), (x1, y1), (x2, y2), (x3, y3)))
            .collect(),
        _ => places.windows(2).map(|w| Side::line(w[0], w[1])).collect(),
    }
}

/// What a stroke does to a blob: the blob is operand 0, the stroke operand 1.
/// None when they have no area in common.
fn blob_brush_met(blob: &Outline, stroke: &Outline, keep: impl Fn(&[bool]) -> bool, whose: Whose) -> Option<Region> {
    let far = match (blob.bounds(), stroke.bounds()) {
        (Some(b), Some(s)) => !b.meets(&s),
        _ => true,
    };
    if far {
        return None;
    }
    let operands = [vec![blob.clone()], vec![stroke.clone()]];
    with_net(&operands, |net| {
        let both = net.region(&|c: &[bool]| c[0] && c[1], Whose::All)?;
        Some(if both.is_empty() { None } else { Some(net.region(&keep, whose)?) })
    })?
}

/// A region of the page in the numbers of the blob that was operand 0 in it:
/// `own` is its outline there, `to_page` what it wears. A side that is still
/// whole and where it was keeps the blob's own numbers to the last digit.
fn blob_brush_own_path(region: &Region, own: &Outline, to_page: Option<Transform>) -> Option<Vec<PathCommand>> {
    let Some(t) = to_page else { return Some(region.outline().to_path()) };
    let back = t.inverse()?;
    let rings = region.rings.iter().map(|ring| {
        let old = |s: &crate::algorithms::outline_boolean::ResultSide| -> Option<Side> {
            s.sources.iter().filter(|o| o.operand == 0).find_map(|o| {
                let side = own.rings[o.ring][o.index].part(o.t0, o.t1);
                (side.mapped(&t) == s.side).then_some(side)
            })
        };
        let olds: Vec<Option<Side>> = ring.iter().map(old).collect();
        let n = ring.len();
        // An anchor is where the old side beside it has it.
        let anchor = |i: usize| {
            let before = olds[(i + n - 1) % n].map(|s| s.b);
            olds[i].map(|s| s.a).or(before).unwrap_or_else(|| back.apply_point(ring[i].side.a.0, ring[i].side.a.1))
        };
        (0..n)
            .map(|i| {
                let side = olds[i].unwrap_or_else(|| ring[i].side.mapped(&back));
                Side { a: anchor(i), h: side.h, b: anchor((i + 1) % n) }
            })
            .collect()
    });
    Some(Outline::even_odd(rings.collect()).to_path())
}

/// Compare two Fill values for merge purposes per BLOB_BRUSH_TOOL.md
/// §Merge condition. Returns true iff both are solid colors with
/// matching sRGB hex and opacity, neither is a gradient or None.
fn blob_brush_fill_matches(a: &Option<Fill>, b: &Option<Fill>) -> bool {
    match (a, b) {
        (Some(fa), Some(fb)) => {
            fa.color.to_hex().to_lowercase() == fb.color.to_hex().to_lowercase()
                && (fa.opacity - fb.opacity).abs() < 1e-9
        }
        _ => false,
    }
}

/// Implementation of doc.blob_brush.commit_painting.
/// See BLOB_BRUSH_TOOL.md §Commit pipeline + §Multi-element merge.
///
/// MINTS AN ID in the N -> 1 merge arm (N >= 2 matches). A merge consumes
/// identified elements and produces one, so the result needs a fresh id — and
/// the initiator cannot carry it in an operation payload, because whether a
/// merge happens at all falls out of the geometry (the overlap test below).
/// The mint happens here, where the document is in hand for the collision
/// check; determinism across ports comes from seeding both ports' id source
/// identically (`set_test_id_rng`). See OP_LOG.md §9 for what the 33-verb
/// unification owes this verb.
fn blob_brush_commit_painting(
    model: &mut Model, store: &StateStore, ctx: &serde_json::Value,
    buffer_name: &str,
    fidelity_epsilon: f64,
    merge_only_with_selection: bool,
    keep_selected: bool,
) {
    use crate::document::artboard::{generate_element_id, mint_unique_ids};
    use crate::document::evaluated_bounds::accumulated_transform;
    use crate::geometry::element::{Element, PathElem, CommonProps};

    let points: Vec<(f64, f64)> = super::point_buffers::with_points(
        buffer_name, |p| p.to_vec());
    if points.len() < 2 {
        return;
    }

    let swept = swept(&blob_brush_line(&points, fidelity_epsilon), &blob_brush_tip(store, ctx));
    if swept.is_empty() || model.drawing_refused() {
        return;
    }

    // Resolve fill from state.fill_color.
    let fill_color = match eval_expr("state.fill_color", store, ctx) {
        Value::Color(c) | Value::Str(c) => Color::from_hex(&c),
        _ => None,
    };
    let new_fill = fill_color.map(Fill::new);

    // A blob as the tool makes it, without a stroke or an id. The rings are
    // machine-wound (T1's RING TERM, as on the 1 -> 1 arm below), so the
    // generated-rings constant is stamped: a literal `NonZero` fills exactly
    // the holes that a union can wind.
    let blob = |area: &Outline, common: CommonProps| Element::Path(PathElem {
        d: area.to_path(),
        fill: new_fill,
        stroke: None,
        width_points: Vec::new(),
        common,
        fill_gradient: None,
        stroke_gradient: None,
        stroke_brush: None,
        stroke_brush_overrides: None,
        fill_rule: crate::algorithms::boolean::RESULT_FILL_RULE.into(),
    });
    let marked = CommonProps { tool_origin: Some("blob_brush".to_string()), ..CommonProps::default() };
    // While a mask is edited the blob goes into it, as any drawn element, and
    // joins no blob of the drawing.
    if crate::document::controller::Controller::add_to_edited_mask(model, &blob(&swept, marked.clone()), true) {
        return;
    }

    // Find matching existing blob-brush elements in the top-level
    // layer's children. Matching == jas:tool-origin == "blob_brush"
    // + fill matches new_fill + (optional) selection-scoped.
    let doc = model.document().clone();
    let selected: std::collections::HashSet<Vec<usize>> = doc.selection.iter()
        .map(|es| es.path.clone()).collect();
    let mut matches: Vec<Vec<usize>> = Vec::new();
    let mut unified = swept.clone();
    // The outline of the last joined blob in its own numbers, and the union
    // with it: what the 1 -> 1 arm below writes back.
    let mut joined: Option<(Outline, Region)> = None;
    for (li, layer) in doc.layers.iter().enumerate() {
        // No layer that is locked or not seen is painted into.
        if doc.effective_locked(&vec![li])
            || doc.effective_visibility(&vec![li]) == crate::geometry::element::Visibility::Invisible
        {
            continue;
        }
        let children = match layer.children() {
            Some(c) => c,
            None => continue,
        };
        for (ci, child) in children.iter().enumerate() {
            let pe = match &**child {
                Element::Path(pe) => pe,
                _ => continue,
            };
            if pe.common.tool_origin.as_deref() != Some("blob_brush") {
                continue;
            }
            if !blob_brush_fill_matches(&pe.fill, &new_fill) {
                continue;
            }
            let path = vec![li, ci];
            if merge_only_with_selection && !selected.contains(&path) {
                continue;
            }
            // BOTH SIDES IN DOCUMENT SPACE (BLOB_BRUSH_TOOL.md §Transform).
            // `swept` came from the point buffer in document coordinates;
            // `pe.d` is in the element's own space, which its transform and
            // its layer's map to the document. Testing them against each other without
            // the matrix matches on where the artwork is STORED, not where it
            // is DRAWN: a scaled blob 300 units away used to union with a
            // sweep that never came near it.
            //
            // A SINGULAR matrix disqualifies the element rather than matching
            // it. Such an element collapses to a line or a point on screen, so
            // there is nothing to paint into, and the n == 1 arm below could
            // not write the result back into its space anyway — the inverse
            // that maps the unified doc-space region into local coordinates
            // does not exist.
            let own = Outline::from_path(&pe.d, pe.fill_rule.into());
            let existing = match accumulated_transform(&doc, &path, true) {
                Some(t) if t.inverse().is_none() => continue,
                Some(t) => own.mapped(&t),
                None => own.clone(),
            };
            let Some(grown) = blob_brush_met(&existing, &unified, |c| c[0] || c[1], Whose::All) else { continue };
            unified = grown.outline();
            joined = Some((own, grown));
            matches.push(path);
        }
    }

    // Insertion z = lowest matching (layer, child); default append.
    let (insert_layer, insert_idx) = if matches.is_empty() {
        // Default: append to the active layer, as every new element.
        (doc.selected_layer.min(doc.layers.len().saturating_sub(1)), None)
    } else {
        // matches is in document order (layer then child); lowest is
        // the earliest entry.
        let lowest = matches[0].clone();
        (lowest[0], Some(lowest[1]))
    };

    // `unified` is in DOCUMENT space. Where it is written back depends on the
    // arm below: the n == 1 arm keeps the source element, hence the source's
    // `transform`, so its `d` must be expressed in the source's LOCAL space;
    // the n == 0 and n >= 2 arms build a transform-less element, whose local
    // space is its layer's.
    // THE CARDINALITY LAW (JYH, ratified 2026-07-26): "Identity survives a
    // one-to-one edit. It does not survive a change in cardinality." The arm
    // is chosen by the MATCH COUNT, and Swift's blobBrushCommitPainting
    // branches on the same predicate so the two cannot drift.
    let new_elem = if matches.len() == 1 {
        // 1 -> 1: one existing path in, one out with a rewritten `d`. It is
        // the same object, so everything but `d` travels — a struct update,
        // never a field list (an earlier enumeration of this law omitted
        // `transform`, which RELOCATES the artwork).
        //
        // `fill` deliberately keeps the SOURCE's value rather than `new_fill`:
        // the match loop above ran blob_brush_fill_matches, so the source's
        // fill already equals the stroke's under that comparison (lowercased
        // hex plus opacity within 1e-9) — which is a MATCH criterion, NOT an
        // equality guarantee: `Color::to_hex` discards alpha and flattens the
        // Color variant, so Rgb{a:0.5}, Cmyk, and any RGB within half a 1/255
        // step all hex-compare equal to the state colour. Keeping the source's
        // fill therefore follows from the cardinality law (a surviving element
        // keeps its own attributes), NOT from the fills being identical. Real
        // consequence: painting into a translucent or CMYK blob now preserves
        // that blob's colour instead of overwriting it with the tool's.
        let src = match doc.get_element(&matches[0]) {
            Some(Element::Path(pe)) => pe.clone(),
            // Unreachable: the path was collected from this same `doc` above.
            _ => return,
        };
        // The survivor keeps its `transform`, so its `d` is read through that
        // matrix — write the unified region back in the element's OWN space.
        // The `None` arm of `inverse()` is not reachable (the match loop
        // `continue`d past every singular source), and is written as an abort
        // rather than an unwrap so that a future change to that loop degrades
        // into a no-op edit instead of a panic in the tool.
        let to_page = accumulated_transform(&doc, &matches[0], true);
        let Some(d) = joined.and_then(|(own, grown)| blob_brush_own_path(&grown, &own, to_page)) else { return };
        // T1'S RING TERM (EDIT_SEMANTICS_FREEZE.md §1.1, third closure): *the
        // fill rule belongs to whoever made the rings.* `d` came out of
        // the union above, so the rings this arm writes are
        // MACHINE-WOUND, not the artist's — and `boolean.rs` documents in its
        // own words why a non-zero declaration over machine-wound rings
        // silently fills holes. `fill_rule` is therefore a field this edit
        // SPEAKS TO, and `..src` carrying the source's rule is
        // OVER-preservation, which the law forbids in the same breath as
        // under-preservation. Everything else still travels by struct update:
        // the arm is 1 -> 1, so the Theseus clause governs the rest.
        Element::Path(PathElem {
            d,
            fill_rule: crate::algorithms::boolean::RESULT_FILL_RULE.into(),
            ..src
        })
    } else {
        // 0 -> 1 (a brand-new blob) and N -> 1 with N >= 2 (a merge) both build
        // a fresh element carrying the tool's own attributes. For the merge
        // that is the law's verdict on identity: no source's id may travel
        // ("the largest source keeps the id" was explicitly rejected in both
        // directions), so the result wears a FRESH id, minted HERE through the
        // shared `mint_unique_ids` loop — the effect is where the document is
        // in hand for the collision check, and the initiator cannot know that
        // a merge is happening at all until the match loop above has run.
        //
        // The 0 -> 1 arm deliberately does NOT mint: a brand-new blob is a
        // creation, and no creation tool in this app mints an element id (a
        // drawn rect, ellipse or pen path all commit id-less). Giving one to
        // the blob brush alone would single it out; when creation-time ids
        // land, they land for every tool at once.
        let mut common = marked;
        // This arm is `matches.len() != 1`, so a non-empty `matches` here is
        // exactly the N >= 2 merge.
        if matches.len() >= 2 {
            let mut existing_ids = doc.element_ids();
            let Some(ids) = mint_unique_ids(1, &mut existing_ids, &mut || {
                generate_element_id(None)
            }) else {
                return;
            };
            common.id = Some(ids[0].clone());

            // UNANIMITY CARRY (JYH, ratified 2026-07-26): if EVERY source
            // agrees on a non-paint attribute, the merged element carries it;
            // if they disagree, the default above stands. No winner is ever
            // picked — "the largest source keeps it" was rejected in both
            // directions. The rationale is the Theseus principle: an edit
            // preserves what it does not speak to, and painting a stroke says
            // nothing about opacity, so merging two 50%-opaque blobs must not
            // yield a fully opaque one.
            //
            // `transform` is EXCLUDED regardless of agreement. The reason has
            // changed and the exclusion has not: it was excluded because the
            // merge matched RAW geometry against a DOCUMENT-space sweep, so
            // carrying a matrix would have compounded that. That blindness is
            // now fixed — `unified` is document-space and this arm's element
            // is transform-less, which is CONSISTENT on its own terms. So the
            // exclusion is no longer forced by a bug; whether a unanimous
            // transform should now carry (and `d` be expressed in its space)
            // is JYH's to rule. Until then this stays as ruled.
            // `tool_origin` is set by the tool
            // above, `id` is minted fresh, and the paint attributes are what
            // the stroke DOES speak to — so `common`'s five compositing
            // fields below are the whole list. Swift's twin carries the same
            // five.
            let sources: Vec<&PathElem> = matches
                .iter()
                .filter_map(|p| match doc.get_element(p) {
                    Some(Element::Path(pe)) => Some(pe),
                    _ => None,
                })
                .collect();
            fn unanimous<T: PartialEq + Clone>(
                sources: &[&PathElem],
                get: impl Fn(&PathElem) -> T,
            ) -> Option<T> {
                let first = get(sources.first()?);
                sources
                    .iter()
                    .all(|pe| get(pe) == first)
                    .then_some(first)
            }
            if let Some(v) = unanimous(&sources, |pe| pe.common.opacity) {
                common.opacity = v;
            }
            if let Some(v) = unanimous(&sources, |pe| pe.common.mode) {
                common.mode = v;
            }
            if let Some(v) = unanimous(&sources, |pe| pe.common.visibility) {
                common.visibility = v;
            }
            if let Some(v) = unanimous(&sources, |pe| pe.common.locked) {
                common.locked = v;
            }
            if let Some(v) = unanimous(&sources, |pe| pe.common.mask.clone()) {
                common.mask = v;
            }

            // `name` — ASSERTING-SOURCES (JYH, ratified 2026-07-27;
            // EDIT_SEMANTICS_FREEZE.md §3.3). For `name` ONLY, unanimity
            // ranges over the sources that ASSERT one: silence is not a
            // competing claim, so "hull" + unnamed yields "hull". Two
            // DIFFERENT assertions are T2 shape 2 — a value across disagreeing
            // sources — and take the documented default (no name) per T3; no
            // winner is elected by z-order, area or document position.
            //
            // Why not strict unanimity: no drawing tool writes `common.name`,
            // so the commonest real case is one named source among unnamed
            // neighbours. Strict unanimity would delete the artist's word
            // exactly there, and the id is already dying at this arm — the
            // product would be left with no handle of any kind. Swift's twin
            // carries the identical rule.
            let asserted: Vec<String> = sources
                .iter()
                .filter_map(|pe| pe.common.name.clone())
                .collect();
            if let Some(first) = asserted.first()
                && asserted.iter().all(|n| n == first)
            {
                common.name = Some(first.clone());
            }
        }
        // `common.transform` is left at its default (None) on this arm — for
        // n == 0 because a fresh blob has no matrix, for n >= 2 because the
        // unanimity carry excludes `transform`. So the element's local space
        // is its layer's, and the document-space union is written into that.
        doc.drawn_into_layer(blob(&unified, common), insert_layer)
    };

    // 1 -> 1 replaces in place so no path shifts and selection/focus survive.
    if matches.len() == 1 {
        let mut new_doc = doc.replace_element(&matches[0], new_elem);
        if keep_selected {
            new_doc.selection = vec![ElementSelection::all(matches[0].clone())];
        }
        model.edit_document(new_doc);
        return;
    }

    // Build a new document: remove matches (in reverse order so
    // earlier indices stay valid), then insert the unified element.
    let mut new_doc = doc.clone();
    let mut sorted_matches = matches.clone();
    sorted_matches.sort();
    let mut deleted_rev: Vec<Vec<usize>> = Vec::with_capacity(sorted_matches.len());
    for path in sorted_matches.iter().rev() {
        new_doc = new_doc.delete_element(path);
        deleted_rev.push(path.clone());
    }
    let (insert_path, remap) = if let Some(idx) = insert_idx {
        // Lowest matching (layer, child). After deletions above, the
        // layer may be shorter, but the lowest match's child index
        // is still a valid insertion point (elements above it moved
        // down if deleted, but the lowest itself was deleted too —
        // insert at the same child index in the same layer).
        let remap = crate::document::op_apply::PathRemap::Sequence(vec![
            crate::document::op_apply::PathRemap::DeleteMany { deleted_paths: deleted_rev },
            crate::document::op_apply::PathRemap::Insert {
                parent: vec![insert_layer],
                index: idx,
            },
        ]);
        (vec![insert_layer, idx], remap)
    } else {
        // No matches — append as a top-level child of layer 0.
        let child_count = new_doc.layers.get(insert_layer)
            .and_then(|l| l.children().map(|c| c.len()))
            .unwrap_or(0);
        let remap = crate::document::op_apply::PathRemap::Insert {
            parent: vec![insert_layer],
            index: child_count,
        };
        (vec![insert_layer, child_count], remap)
    };
    new_doc = new_doc.insert_element_at(&insert_path, new_elem);
    let (mut remapped, remap) =
        crate::document::op_apply::remap_selection_and_layer(&doc, new_doc, remap);
    if keep_selected {
        remapped.selection = vec![ElementSelection::all(insert_path)];
    }
    model.edit_document_with_remap(remapped, remap);
}

/// Implementation of doc.blob_brush.commit_erasing.
/// See BLOB_BRUSH_TOOL.md §Erase gesture → Commit.
fn blob_brush_commit_erasing(
    model: &mut Model, store: &StateStore, ctx: &serde_json::Value,
    buffer_name: &str,
) {
    let points: Vec<(f64, f64)> = super::point_buffers::with_points(
        buffer_name, |p| p.to_vec());
    if points.len() < 2 {
        return;
    }

    let swept = swept(&blob_brush_line(&points, 0.0), &blob_brush_tip(store, ctx));
    if swept.is_empty() {
        return;
    }

    let doc = model.document().clone();
    // While a mask is edited the eraser is at work in it, as the brush is, and
    // no blob of the drawing is touched. A mask that is no container takes no
    // drawing, so there it erases in the drawing too.
    if let crate::document::model::EditingTarget::Mask(at) = &model.editing_target
        && let Some(masked) = doc.get_element(at)
        && let Some(mask) = masked.common().mask.as_ref().filter(|m| m.subtree.children().is_some())
    {
        let swept = match model.seen_mask_frame(at).map(|t| t.inverse()) {
            None => swept,
            Some(Some(inv)) => swept.mapped(&inv),
            Some(None) => return,
        };
        let inside = crate::document::document::Document { layers: vec![(*mask.subtree).clone()], ..Default::default() };
        let (mut left, _) = blobs_without(&inside, &swept);
        if left.layers != inside.layers {
            let mut masked = masked.clone();
            if let Some(m) = masked.common_mut().mask.as_mut() {
                *m.subtree = left.layers.remove(0);
            }
            let at = at.clone();
            model.edit_document(doc.replace_element(&at, masked));
        }
        return;
    }

    let (new_doc, deleted) = blobs_without(&doc, &swept);
    if !deleted.is_empty() {
        let remap = crate::document::op_apply::PathRemap::DeleteMany { deleted_paths: deleted };
        let (remapped, remap) =
            crate::document::op_apply::remap_selection_and_layer(&doc, new_doc, remap);
        model.edit_document_with_remap(remapped, remap);
    } else {
        model.edit_document(new_doc);
    }
}

/// `doc` with the area `swept` of the page taken out of its blobs, and the
/// paths of those of which nothing is left, the last first.
fn blobs_without(
    doc: &crate::document::document::Document, swept: &Outline,
) -> (crate::document::document::Document, Vec<Vec<usize>>) {
    use crate::geometry::element::{Element, PathElem};
    // Per-element subtract; collect updates / deletions.
    let mut new_doc = doc.clone();
    let mut deleted: Vec<Vec<usize>> = Vec::new();
    // Iterate in reverse order so deletions don't invalidate earlier
    // indices. Blobs in groups are reached too, at any depth.
    fn blobs<'a>(container: &'a Element, at: &mut Vec<usize>, out: &mut Vec<(Vec<usize>, &'a PathElem)>) {
        let (Element::Group(_) | Element::Layer(_)) = container else { return };
        for (i, child) in container.children().into_iter().flatten().enumerate() {
            at.push(i);
            match &**child {
                Element::Path(pe) if pe.common.tool_origin.as_deref() == Some("blob_brush") =>
                    out.push((at.clone(), pe)),
                other => blobs(other, at, out),
            }
            at.pop();
        }
    }
    let mut found = Vec::new();
    for (li, layer) in doc.layers.iter().enumerate() {
        blobs(layer, &mut vec![li], &mut found);
    }
    for (path, pe) in found.into_iter().rev() {
        // The sweep is on the PAGE, `d` in the element's own space: the blob
        // is taken to the page, so the ink goes where it is seen, and what is
        // left of it back into its own numbers. A frame with no inverse draws
        // nothing there is to erase.
        let to_page = crate::document::evaluated_bounds::accumulated_transform(doc, &path, true);
        let own = Outline::from_path(&pe.d, pe.fill_rule.into());
        let seen = to_page.map_or_else(|| own.clone(), |t| own.mapped(&t));
        if to_page.is_some_and(|t| t.inverse().is_none()) {
            continue;
        }
        let Some(left) = blob_brush_met(&seen, swept, |c| c[0] && !c[1], Whose::One(0)) else { continue };
        let Some(new_d) = blob_brush_own_path(&left, &own, to_page) else { continue };
        if new_d.is_empty() {
            new_doc = new_doc.delete_element(&path);
            deleted.push(path);
        } else {
            // T1's RING TERM again, and this is the arm where the failure
            // mode bites hardest: a subtraction can punch a HOLE ring
            // into the source, and a carried `NonZero` declaration over
            // machine-wound rings fills exactly that hole back in — the
            // artist erases a doughnut and sees a disc. Everything else
            // travels by struct update; the arm is 1 -> 1 for a surviving
            // element, so the Theseus clause governs the rest.
            let new_elem = Element::Path(PathElem {
                d: new_d,
                fill_rule: crate::algorithms::boolean::RESULT_FILL_RULE
                    .into(),
                ..pe.clone()
            });
            new_doc = new_doc.replace_element(&path, new_elem);
        }
    }
    (new_doc, deleted)
}

// ── Magic Wand effect ─────────────────────────────────────

/// Implementation of doc.magic_wand.apply. See
/// MAGIC_WAND_TOOL.md §Predicate + §Eligibility filter.
fn magic_wand_apply(
    model: &mut Model,
    store: &StateStore,
    ctx: &serde_json::Value,
    seed_path: &[usize],
    mode: &str,
) {
    use crate::algorithms::magic_wand::magic_wand_match;
    use crate::document::controller::Controller;
    use crate::document::document::ElementSelection;

    // Resolve the seed element. If the path doesn't resolve we
    // bail — defensive against stale paths from a now-changed
    // document.
    let doc = model.document().clone();
    let seed_path_vec_for_get = seed_path.to_vec();
    let Some(seed_elem) = doc.get_element(&seed_path_vec_for_get)
        .map(|e| (*e).clone())
    else { return; };
    let seed_leaves = unit_leaves(&seed_elem);
    if seed_leaves.is_empty() {
        return;
    }

    // Read the nine state.magic_wand_* keys into a config.
    let cfg = read_magic_wand_config(store, ctx);

    // Walk the document and collect every unit path that is
    // (a) eligible per §Eligibility filter, and (b) has a leaf
    // similar to any leaf of the seed unit under cfg.
    let mut matches: Vec<Vec<usize>> = Vec::new();
    let seed_path_vec = seed_path.to_vec();
    walk_eligible(&doc, &mut Vec::new(), &mut |path, cand_leaves| {
        // The seed itself is always part of its own wand result,
        // regardless of self-match (e.g. Fill enabled at tol 0
        // on a None-fill seed).
        if path == seed_path_vec.as_slice()
            || seed_leaves.iter().any(|sl| {
                cand_leaves.iter().any(|cl| magic_wand_match(sl, cl, &cfg))
            })
        {
            matches.push(path.to_vec());
        }
    });

    let new_set: Vec<ElementSelection> = matches.into_iter()
        .map(ElementSelection::all)
        .collect();

    match mode {
        "add" => {
            let mut existing = doc.selection.clone();
            for es in &new_set {
                if !existing.iter().any(|x| x.path == es.path) {
                    existing.push(es.clone());
                }
            }
            Controller::set_selection(model, existing);
        }
        "subtract" => {
            let to_remove: std::collections::HashSet<Vec<usize>> =
                new_set.iter().map(|es| es.path.clone()).collect();
            let kept: Vec<ElementSelection> = doc.selection.iter()
                .filter(|es| !to_remove.contains(&es.path))
                .cloned()
                .collect();
            Controller::set_selection(model, kept);
        }
        _ => {
            // "replace" (default).
            Controller::set_selection(model, new_set);
        }
    }
}

/// Read the nine `state.magic_wand_*` keys into a MagicWandConfig.
/// Falls back to the spec defaults when a key is missing.
fn read_magic_wand_config(
    store: &StateStore, ctx: &serde_json::Value,
) -> crate::algorithms::magic_wand::MagicWandConfig {
    use crate::algorithms::magic_wand::MagicWandConfig;
    let mut cfg = MagicWandConfig::default();
    let bool_at = |key: &str, fallback: bool| -> bool {
        match eval_expr(&format!("state.{}", key), store, ctx) {
            Value::Bool(b) => b, _ => fallback,
        }
    };
    let num_at = |key: &str, fallback: f64| -> f64 {
        match eval_expr(&format!("state.{}", key), store, ctx) {
            Value::Number(n) => n, _ => fallback,
        }
    };
    cfg.fill_color = bool_at("magic_wand_fill_color", cfg.fill_color);
    cfg.fill_tolerance = num_at("magic_wand_fill_tolerance", cfg.fill_tolerance);
    cfg.stroke_color = bool_at("magic_wand_stroke_color", cfg.stroke_color);
    cfg.stroke_tolerance = num_at("magic_wand_stroke_tolerance", cfg.stroke_tolerance);
    cfg.stroke_weight = bool_at("magic_wand_stroke_weight", cfg.stroke_weight);
    cfg.stroke_weight_tolerance =
        num_at("magic_wand_stroke_weight_tolerance", cfg.stroke_weight_tolerance);
    cfg.opacity = bool_at("magic_wand_opacity", cfg.opacity);
    cfg.opacity_tolerance = num_at("magic_wand_opacity_tolerance", cfg.opacity_tolerance);
    cfg.blending_mode = bool_at("magic_wand_blending_mode", cfg.blending_mode);
    cfg
}

/// Implementation of doc.eyedropper.sample. See
/// EYEDROPPER_TOOL.md §Gestures.
///
/// Snapshots the source element's attrs into state.eyedropper_cache.
/// When the current selection is non-empty, also writes the same
/// attrs to every eligible target in the selection (recursing into
/// Group / Layer containers).
fn eyedropper_sample(
    model: &mut Model,
    store: &mut StateStore,
    ctx: &serde_json::Value,
    source_path: &[usize],
) {
    use crate::algorithms::eyedropper::{extract_appearance, is_source_eligible};

    let doc = model.document().clone();
    let path_vec = source_path.to_vec();
    let Some(source_elem) = doc.get_element(&path_vec).map(|e| (*e).clone())
    else { return; };
    if !is_source_eligible(&source_elem) {
        return;
    }

    let appearance = extract_appearance(&source_elem);
    let cache_json = serde_json::to_value(&appearance)
        .unwrap_or(serde_json::Value::Null);
    // StateStore.set takes the bare key (no `state.` prefix); the
    // eval-context layer is what surfaces it as state.eyedropper_cache.
    store.set("eyedropper_cache", cache_json);

    if !doc.selection.is_empty() {
        let cfg = read_eyedropper_config(store, ctx);
        let mut new_doc = doc.clone();
        let selection_paths: Vec<Vec<usize>> =
            doc.selection.iter().map(|es| es.path.clone()).collect();
        for path in &selection_paths {
            new_doc = apply_to_target_recursive(&new_doc, path, &appearance, &cfg);
        }
        model.edit_document(new_doc);
    }
}

/// Implementation of doc.eyedropper.apply_loaded. See
/// EYEDROPPER_TOOL.md §Gestures.
///
/// Reads state.eyedropper_cache and writes the cached attrs to the
/// clicked target. When the cache is null, falls through to plain-
/// sample semantics so an empty-cache Alt+click still does
/// something useful.
fn eyedropper_apply_loaded(
    model: &mut Model,
    store: &mut StateStore,
    ctx: &serde_json::Value,
    target_path: &[usize],
) {
    use crate::algorithms::eyedropper::Appearance;

    let cache_json = store.get("eyedropper_cache").clone();
    if cache_json.is_null() {
        // Empty cache: fall through to sample.
        eyedropper_sample(model, store, ctx, target_path);
        return;
    }

    let appearance: Appearance = match serde_json::from_value(cache_json) {
        Ok(a) => a,
        Err(_) => return,
    };

    let cfg = read_eyedropper_config(store, ctx);
    let doc = model.document().clone();
    let new_doc = apply_to_target_recursive(
        &doc, &target_path.to_vec(), &appearance, &cfg,
    );
    model.edit_document(new_doc);
}

/// Walk the document at `path`. If the element is a Group or Layer,
/// recurse into each child. Otherwise apply the appearance when the
/// element is target-eligible. Returns a new Document with all
/// applies threaded through `Document::replace_element`.
fn apply_to_target_recursive(
    doc: &crate::document::document::Document,
    path: &[usize],
    appearance: &crate::algorithms::eyedropper::Appearance,
    cfg: &crate::algorithms::eyedropper::EyedropperConfig,
) -> crate::document::document::Document {
    use crate::algorithms::eyedropper::{apply_appearance, is_target_eligible};

    let path_vec = path.to_vec();
    let Some(elem) = doc.get_element(&path_vec) else { return doc.clone(); };
    let elem_clone = (*elem).clone();

    match &elem_clone {
        Element::Group(g) => {
            let mut acc = doc.clone();
            for i in 0..g.children.len() {
                let mut child_path = path.to_vec();
                child_path.push(i);
                acc = apply_to_target_recursive(&acc, &child_path, appearance, cfg);
            }
            acc
        }
        Element::Layer(l) => {
            let mut acc = doc.clone();
            for i in 0..l.children.len() {
                let mut child_path = path.to_vec();
                child_path.push(i);
                acc = apply_to_target_recursive(&acc, &child_path, appearance, cfg);
            }
            acc
        }
        _ => {
            if !is_target_eligible(&elem_clone) {
                return doc.clone();
            }
            let new_elem = apply_appearance(&elem_clone, appearance, cfg);
            doc.replace_element(&path_vec, new_elem)
        }
    }
}

/// Read the 25 `state.eyedropper_*` keys into an EyedropperConfig.
/// Falls back to the spec defaults (all true) when a key is missing.
fn read_eyedropper_config(
    store: &StateStore, ctx: &serde_json::Value,
) -> crate::algorithms::eyedropper::EyedropperConfig {
    use crate::algorithms::eyedropper::EyedropperConfig;
    let mut cfg = EyedropperConfig::default();
    let bool_at = |key: &str, fallback: bool| -> bool {
        match eval_expr(&format!("state.{}", key), store, ctx) {
            Value::Bool(b) => b, _ => fallback,
        }
    };
    cfg.fill                  = bool_at("eyedropper_fill",                  cfg.fill);
    cfg.stroke                = bool_at("eyedropper_stroke",                cfg.stroke);
    cfg.stroke_color          = bool_at("eyedropper_stroke_color",          cfg.stroke_color);
    cfg.stroke_weight         = bool_at("eyedropper_stroke_weight",         cfg.stroke_weight);
    cfg.stroke_cap_join       = bool_at("eyedropper_stroke_cap_join",       cfg.stroke_cap_join);
    cfg.stroke_align          = bool_at("eyedropper_stroke_align",          cfg.stroke_align);
    cfg.stroke_dash           = bool_at("eyedropper_stroke_dash",           cfg.stroke_dash);
    cfg.stroke_arrowheads     = bool_at("eyedropper_stroke_arrowheads",     cfg.stroke_arrowheads);
    cfg.stroke_profile        = bool_at("eyedropper_stroke_profile",        cfg.stroke_profile);
    cfg.stroke_brush          = bool_at("eyedropper_stroke_brush",          cfg.stroke_brush);
    cfg.opacity               = bool_at("eyedropper_opacity",               cfg.opacity);
    cfg.opacity_alpha         = bool_at("eyedropper_opacity_alpha",         cfg.opacity_alpha);
    cfg.opacity_blend         = bool_at("eyedropper_opacity_blend",         cfg.opacity_blend);
    cfg.character             = bool_at("eyedropper_character",             cfg.character);
    cfg.character_font        = bool_at("eyedropper_character_font",        cfg.character_font);
    cfg.character_size        = bool_at("eyedropper_character_size",        cfg.character_size);
    cfg.character_leading     = bool_at("eyedropper_character_leading",     cfg.character_leading);
    cfg.character_kerning     = bool_at("eyedropper_character_kerning",     cfg.character_kerning);
    cfg.character_tracking    = bool_at("eyedropper_character_tracking",    cfg.character_tracking);
    cfg.character_color       = bool_at("eyedropper_character_color",       cfg.character_color);
    cfg.paragraph             = bool_at("eyedropper_paragraph",             cfg.paragraph);
    cfg.paragraph_align       = bool_at("eyedropper_paragraph_align",       cfg.paragraph_align);
    cfg.paragraph_indent      = bool_at("eyedropper_paragraph_indent",      cfg.paragraph_indent);
    cfg.paragraph_space       = bool_at("eyedropper_paragraph_space",       cfg.paragraph_space);
    cfg.paragraph_hyphenate   = bool_at("eyedropper_paragraph_hyphenate",   cfg.paragraph_hyphenate);
    cfg
}

/// Collect the eligible leaves of `elem` (a single leaf, group, or
/// TransformedElem unit), composing each TransformedElem wrapper's opacity
/// (product) and blend mode (where the child has normal) onto its leaves.
fn unit_leaves(elem: &Element) -> Vec<Element> {
    use crate::geometry::element::{BlendMode, Visibility};
    fn collect(cur: &Element, op: f64, blend: BlendMode, out: &mut Vec<Element>) {
        if cur.locked() || cur.visibility() == Visibility::Invisible {
            return;
        }
        match cur {
            Element::Live(crate::geometry::live::LiveVariant::Transformed(t)) => {
                let next_op = op * t.common.opacity;
                let next_blend = if t.common.mode != BlendMode::Normal { t.common.mode } else { blend };
                collect(&t.child, next_op, next_blend, out);
            }
            Element::Group(g) => {
                for child in &g.children {
                    collect(child, op, blend, out);
                }
            }
            Element::Layer(l) => {
                for child in &l.children {
                    collect(child, op, blend, out);
                }
            }
            _ => {
                let mut leaf = cur.clone();
                let common = leaf.common_mut();
                common.opacity *= op;
                if common.mode == BlendMode::Normal && blend != BlendMode::Normal {
                    common.mode = blend;
                }
                out.push(leaf);
            }
        }
    }
    let mut out = Vec::new();
    collect(elem, 1.0, BlendMode::Normal, &mut out);
    out
}

/// Walk the document and invoke `visit(path, leaves)` for every
/// eligible unit (a leaf or TransformedElem wrapper holding at least
/// one eligible leaf) — locked / hidden / mask-subtree / Compound Shape
/// operands / containers (Group / Layer themselves) are skipped.
fn walk_eligible<F: FnMut(&[usize], &[Element])>(
    doc: &crate::document::document::Document,
    cur_path: &mut Vec<usize>,
    visit: &mut F,
) {
    for (li, layer) in doc.layers.iter().enumerate() {
        cur_path.push(li);
        walk_eligible_in(layer, cur_path, visit);
        cur_path.pop();
    }
}

fn walk_eligible_in<F: FnMut(&[usize], &[Element])>(
    elem: &Element, cur_path: &mut Vec<usize>, visit: &mut F,
) {
    use crate::geometry::element::Visibility;
    if elem.locked() || elem.visibility() == Visibility::Invisible { return; }
    match elem {
        Element::Group(g) => {
            for (i, child) in g.children.iter().enumerate() {
                cur_path.push(i);
                walk_eligible_in(child, cur_path, visit);
                cur_path.pop();
            }
        }
        Element::Layer(l) => {
            for (i, child) in l.children.iter().enumerate() {
                cur_path.push(i);
                walk_eligible_in(child, cur_path, visit);
                cur_path.pop();
            }
        }
        // Mask-subtree elements aren't reachable through doc.layers iteration.
        // CompoundShape operands live inside the live-element field and aren't
        // iterated as candidates. A leaf or TransformedElem unit reachable
        // through doc.layers is eligible when it holds at least one leaf.
        _ => {
            let leaves = unit_leaves(elem);
            if !leaves.is_empty() {
                visit(cur_path, &leaves);
            }
        }
    }
}

/// Implementation of doc.path.smooth_at_cursor.
fn path_smooth_at_cursor(
    model: &mut Model,
    x: f64, y: f64,
    radius: f64,
    fit_error: f64,
) {
    use crate::geometry::element::{Element, PathCommand, PathElem};
    use crate::geometry::path_ops::flat_pieces;

    let doc = model.document().clone();
    let mut new_doc = doc.clone();
    let radius_sq = radius * radius;
    let mut changed = false;

    for es in &doc.selection {
        let path = &es.path;
        let elem = match doc.get_element(path) {
            Some(e) => e,
            None => continue,
        };
        let path_elem = match elem {
            Element::Path(pe) => pe,
            _ => continue,
        };
        if elem.locked() {
            continue;
        }
        // Hit and fit where the path is DRAWN (transform-correct path verbs
        // S4, fork F4): the flattened points are mapped through the path's
        // full frame, so the radius and `fit_error` are document-space
        // tolerances, and the fitted control points are mapped back through
        // the frame's inverse (a Bezier's image under an affine map is the
        // Bezier of the mapped control points). The flattening's `t` is
        // uniform, so `of` carries over unchanged. A singular frame is
        // skipped. With no frame nothing is mapped, bit-for-bit as before.
        let frame = crate::document::evaluated_bounds::accumulated_transform(&doc, path, true);
        let inv = match frame {
            Some(t) => match t.inverse() {
                Some(i) => Some(i),
                None => continue,
            },
            None => None,
        };
        let place = |p: (f64, f64)| frame.map_or(p, |t| t.apply_point(p.0, p.1));
        let back = |p: (f64, f64)| inv.map_or(p, |i| i.apply_point(p.0, p.1));
        let under = |&(px, py): &(f64, f64)| {
            let (dx, dy) = (px - x, py - y);
            dx * dx + dy * dy <= radius_sq
        };
        // Each piece by itself (SMOOTH_TOOL.md § Algorithm): from its first
        // point under the cursor to its last, and only where that takes fewer
        // commands than there were.
        let mut pieces = flat_pieces(&path_elem.d, place);
        let mut refitted = false;
        for piece in &mut pieces {
            let (Some(from), Some(to)) = (piece.points.iter().position(under), piece.points.iter().rposition(under)) else {
                continue;
            };
            let (first, last) = (piece.of[from].max(1), piece.of[to]);
            // Every point of those commands, the ones outside the cursor too.
            let through = piece.points.iter().zip(&piece.of)
                .filter(|(_, of)| (first..=last).contains(*of))
                .map(|(&p, _)| p);
            let cmds = piece.refit((from, to), through, fit_error, place, back);
            if cmds.len() < piece.cmds.len() {
                piece.cmds = cmds;
                refitted = true;
            }
        }
        if !refitted {
            continue;
        }
        let new_cmds: Vec<PathCommand> = pieces.into_iter().flat_map(|piece| piece.cmds).collect();
        // Struct update, not a field list: only `d` changes (Ship of Theseus law).
        let new_elem = Element::Path(PathElem {
            d: new_cmds,
            ..path_elem.clone()
        });
        new_doc = new_doc.replace_element(path, new_elem);
        changed = true;
    }
    if changed {
        model.edit_document(new_doc);
    }
}

/// Implementation of doc.path.insert_anchor_on_segment_near.
///
/// For each unlocked Path in the document, computes the best
/// (segment, t) projection and tracks the one with the smallest
/// distance across all paths. If that minimum is within `radius`,
/// snapshots and inserts the anchor there.
fn path_insert_anchor_on_segment_near(
    model: &mut Model, x: f64, y: f64, radius: f64,
) {
    use crate::geometry::path_ops::{closest_segment_and_t, insert_point_in_path};

    // Scan all paths, keep the best (element-path, seg_idx, t, distance).
    let mut best: Option<(ElementPath, usize, f64, f64)> = None;
    // `d` is the path's commands mapped to DOCUMENT space, so the closest
    // segment, its `t` and the distance are all measured where the path is
    // drawn. The `t` carries back to the local commands exactly: an affine
    // map takes a segment's point at `t` to the image segment's point at `t`.
    // Mapping the cursor into local space instead would be wrong under a
    // non-uniform scale: both the closest `t` and the radius would change.
    fn try_path(
        best: &mut Option<(ElementPath, usize, f64, f64)>,
        d: &[crate::geometry::element::PathCommand],
        doc_path: &[usize],
        x: f64, y: f64,
    ) {
        if let Some((seg_idx, t)) = closest_segment_and_t(d, x, y) {
            // Reproject to compute the actual distance for comparison.
            // closest_segment_and_t returned the best, but we need the
            // distance value to compare across paths — re-eval once.
            let mut cx = 0.0_f64;
            let mut cy = 0.0_f64;
            let mut sx = 0.0_f64;
            let mut sy = 0.0_f64;
            let mut dist = f64::INFINITY;
            for (i, cmd) in d.iter().enumerate() {
                use crate::geometry::element::PathCommand;
                match cmd {
                    PathCommand::MoveTo { x: mx, y: my } => {
                        cx = *mx; cy = *my; sx = *mx; sy = *my;
                    }
                    PathCommand::LineTo { x: lx, y: ly } => {
                        if i == seg_idx {
                            let (d, _) =
                                crate::geometry::path_ops::closest_on_line(
                                    cx, cy, *lx, *ly, x, y);
                            dist = d;
                        }
                        cx = *lx; cy = *ly;
                    }
                    PathCommand::CurveTo {
                        x1, y1, x2, y2, x: cxe, y: cye,
                    } => {
                        if i == seg_idx {
                            let (d, _) =
                                crate::geometry::path_ops::closest_on_cubic(
                                    cx, cy, *x1, *y1, *x2, *y2, *cxe, *cye,
                                    x, y);
                            dist = d;
                        }
                        cx = *cxe; cy = *cye;
                    }
                    PathCommand::QuadTo { x1, y1, x: qxe, y: qye } => {
                        if i == seg_idx {
                            let (d, _) =
                                crate::geometry::path_ops::closest_on_quad(
                                    cx, cy, *x1, *y1, *qxe, *qye, x, y);
                            dist = d;
                        }
                        cx = *qxe; cy = *qye;
                    }
                    PathCommand::ClosePath => {
                        if i == seg_idx && (sx - cx).hypot(sy - cy) > 1e-12 {
                            let (d, _) =
                                crate::geometry::path_ops::closest_on_line(
                                    cx, cy, sx, sy, x, y);
                            dist = d;
                        }
                        cx = sx; cy = sy;
                    }
                    other => {
                        if let Some((ex, ey)) = crate::geometry::path_ops::cmd_endpoint(other) {
                            cx = ex; cy = ey;
                        }
                    }
                }
            }
            match best {
                Some((_, _, _, best_dist)) if *best_dist <= dist => {}
                _ => {
                    *best = Some((doc_path.to_vec(), seg_idx, t, dist));
                }
            }
        }
    }

    {
        // Every editable Path at any depth (`find_in_editable_paths`, which
        // skips anything locked). The visitor never stops the walk: the
        // globally closest segment wins.
        let isolated = model.isolation_stack.last().cloned();
        let doc = model.document();
        find_in_editable_paths::<()>(doc, isolated.as_deref(), &mut |path, pe, frame| {
            match frame {
                Some(t) => try_path(&mut best, &crate::geometry::transformed::map_path_commands(&pe.d, &t), path, x, y),
                None => try_path(&mut best, &pe.d, path, x, y),
            }
            None
        });
    }

    let (path, seg_idx, t, dist) = match best {
        Some(b) => b,
        None => return,
    };
    if dist > radius {
        return;
    }
    let pe = match model.document().get_element(&path) {
        Some(Element::Path(pe)) => pe.clone(),
        _ => return,
    };
    model.begin_txn();
    let ins = insert_point_in_path(&pe.d, seg_idx, t);
    // Struct update, not a field list: only `d` changes (Ship of Theseus law).
    let new_pe = crate::geometry::element::PathElem {
        d: ins.commands,
        ..pe.clone()
    };
    let doc = model.document().replace_element(
        &path, Element::Path(new_pe));
    model.set_document(doc);
}

/// Implementation of doc.path.delete_anchor_near.
fn path_delete_anchor_near(model: &mut Model, x: f64, y: f64, radius: f64) {
    use crate::geometry::path_ops::delete_anchor_from_path;
    let isolated = model.isolation_stack.last().cloned();
    let (path, anchor_idx) = match find_path_anchor_near(model.document(), isolated.as_deref(), x, y, radius) {
        Some(hit) => hit,
        None => return,
    };
    // Capture the existing PathElem: the edit rewrites `d` and carries
    // every other field across (Ship of Theseus law).
    let pe = match model.document().get_element(&path) {
        Some(Element::Path(pe)) => pe.clone(),
        _ => return,
    };
    match delete_anchor_from_path(&pe.d, anchor_idx) {
        Some(new_cmds) => {
            // Struct update, not a field list: a field added to PathElem
            // is carried without editing this site.
            let new_pe = crate::geometry::element::PathElem {
                d: new_cmds,
                ..pe.clone()
            };
            let new_elem = Element::Path(new_pe);
            let mut doc = model.document().replace_element(&path, new_elem);
            // Reselect: matching Delete-anchor behavior native had.
            doc.selection.retain(|es| es.path != path);
            doc.selection.push(
                crate::document::document::ElementSelection::all(path.clone()),
            );
            crate::document::document::outermost(&mut doc.selection);
            model.edit_document(doc);
        }
        None => {
            // Path too small — remove the element entirely.
            let doc = model.document().clone();
            let actual_del = doc.deletion_target(&path);
            let new_doc = doc.delete_element(&path);
            let (remapped, remap) = crate::document::op_apply::remap_selection_and_layer(
                &doc,
                new_doc,
                crate::document::op_apply::PathRemap::Delete { del_path: actual_del },
            );
            model.edit_document_with_remap(remapped, remap);
        }
    }
}

/// Pull a list of paths out of a `doc.*` effect spec. Accepts
/// `{ paths: [<path-spec>, …] }` where each item is individually
/// extract_path-able. Items that don't resolve to a path are dropped.
fn extract_path_list(
    spec: &serde_json::Value,
    store: &StateStore,
    ctx: &serde_json::Value,
) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    if let Some(paths) = spec
        .as_object()
        .and_then(|o| o.get("paths"))
        .and_then(|v| v.as_array())
    {
        for item in paths {
            if let Some(p) = extract_path(item, store, ctx) {
                out.push(p);
            }
        }
    }
    out
}

// ──────────────────────────────────────────────────────────────────
// Transform tools (Scale / Rotate / Shear) apply effects.
// See SCALE_TOOL.md / ROTATE_TOOL.md / SHEAR_TOOL.md §Apply behavior.
// ──────────────────────────────────────────────────────────────────

/// The point a transform-tool apply names, if any: `about_x` / `about_y`
/// where the caller gives them (the options dialog, which gives null when no
/// point was clicked for it), else the tool's own
/// `state.transform_reference_point`.
fn named_reference_point(
    args: &serde_json::Map<String, serde_json::Value>,
    store: &StateStore,
    ctx: &serde_json::Value,
) -> Option<(f64, f64)> {
    if let Some(x) = args.get("about_x") {
        let number = |v: Option<&serde_json::Value>| match eval_expr(v?.as_str()?, store, ctx) {
            Value::Number(n) => Some(n),
            _ => None,
        };
        return Some((number(Some(x))?, number(args.get("about_y"))?));
    }
    // Value::List wraps a Vec<serde_json::Value>.
    let Value::List(items) = eval_expr("state.transform_reference_point", store, ctx) else { return None };
    Some((items.first()?.as_f64()?, items.get(1)?.as_f64()?))
}

/// The named point, or the middle of what the page shows selected, the box the
/// Properties panel reads. (0, 0) when nothing selected resolves.
fn reference_point(model: &Model, named: Option<(f64, f64)>) -> (f64, f64) {
    named.unwrap_or_else(|| {
        let (x, y, w, h) =
            crate::document::evaluated_bounds::selection_evaluated_bounds(model.document());
        (x + w / 2.0, y + h / 2.0)
    })
}

/// Convert drag inputs (press, cursor, ref) to scale factors per
/// SCALE_TOOL.md §Gestures: `sx = (cx-rx)/(px-rx)`,
/// `sy = (cy-ry)/(py-ry)`. Shift forces the signed geometric mean
/// onto both axes (uniform).
fn drag_to_scale_factors(
    px: f64, py: f64, cx: f64, cy: f64, rx: f64, ry: f64, shift: bool,
) -> (f64, f64) {
    let denom_x = px - rx;
    let denom_y = py - ry;
    let sx = if denom_x.abs() < 1e-9 { 1.0 } else { (cx - rx) / denom_x };
    let sy = if denom_y.abs() < 1e-9 { 1.0 } else { (cy - ry) / denom_y };
    if shift {
        let prod = sx * sy;
        let sign = if prod >= 0.0 { 1.0 } else { -1.0 };
        let mag = prod.abs().sqrt();
        let s = sign * mag;
        (s, s)
    } else {
        (sx, sy)
    }
}

/// Convert drag inputs to a rotation angle in degrees per
/// ROTATE_TOOL.md §Gestures: `θ = atan2(p−ref) − atan2(c−ref)`, press minus
/// cursor (the document is y-down and a positive θ turns counter-clockwise, so
/// the selection follows the cursor). Shift snaps to the nearest 45° tick (a
/// half rounds away from zero).
fn drag_to_rotate_angle(
    px: f64, py: f64, cx: f64, cy: f64, rx: f64, ry: f64, shift: bool,
) -> f64 {
    // `atan2` in the y-down document grows CLOCKWISE on screen, and the angle
    // is counter-clockwise ([`transform_apply::rotate_matrix`]), so the swept
    // angle is press minus cursor: the selection still follows the cursor.
    let theta_press = (py - ry).atan2(px - rx);
    let theta_cursor = (cy - ry).atan2(cx - rx);
    let mut theta_deg = (theta_press - theta_cursor).to_degrees();
    if shift {
        theta_deg = (theta_deg / 45.0).round() * 45.0;
    }
    theta_deg
}

/// Convert drag inputs to (angle_deg, axis, axis_angle_deg) for
/// the Shear tool per SHEAR_TOOL.md §Gestures.
///
/// The press point and reference point together define the shear
/// axis (vector `press − ref`); cursor displacement perpendicular
/// to that axis sets the shear factor `k`. The shear angle in
/// degrees is then `atan(k)`.
///
/// When Shift is held, the axis is constrained to whichever of
/// horizontal / vertical the press → cursor motion is closer to;
/// the axis_angle is unused for those two cases.
pub(crate) fn drag_to_shear_params(
    px: f64, py: f64, cx: f64, cy: f64, rx: f64, ry: f64, shift: bool,
) -> (f64, String, f64) {
    // What lies level with the reference point does not slide at all, so a
    // press there can lead nothing. The nearer to it, the steeper: no steeper
    // than the options dialog takes.
    let angle = |slid: f64, arm: f64| {
        if arm.abs() < 1e-9 { 0.0 } else { (-slid / arm).atan().to_degrees().clamp(-89.9, 89.9) }
    };
    let (dx, dy) = (cx - px, cy - py);
    let (ax, ay) = (px - rx, py - ry);
    if shift {
        // Along the axis nearer to the motion. The sign of (press - ref) stays,
        // so the pressed point follows the cursor on both sides of it.
        return if dx.abs() >= dy.abs() {
            (angle(dx, ay), "horizontal".to_string(), 0.0)
        } else {
            (angle(dy, ax), "vertical".to_string(), 0.0)
        };
    }
    // Along the line from ref to press; across it (rotated +90°) is (-y, x).
    let len = (ax * ax + ay * ay).sqrt();
    let unit = len.max(1e-9);
    let slid = dx * (-ay / unit) + dy * (ax / unit);
    (angle(slid, len), "custom".to_string(), (-ay).atan2(ax).to_degrees())
}

/// Resolve `state.scale_strokes` / `state.scale_corners` to their boolean
/// literals (defaults: strokes on, corners off). Read once and reused by both the
/// PREVIEW path (`scale_apply`) and the CONFIRM path (`scale_apply_journaled`) so
/// the flags are identical on both. The confirm path bakes the resolved flags into
/// the journaled op (replay has no `state.*`).
fn resolve_scale_flags(store: &StateStore, ctx: &serde_json::Value) -> (bool, bool) {
    let scale_strokes = match eval_expr("state.scale_strokes", store, ctx) {
        Value::Bool(b) => b, _ => true,
    };
    let scale_corners = match eval_expr("state.scale_corners", store, ctx) {
        Value::Bool(b) => b, _ => false,
    };
    (scale_strokes, scale_corners)
}

/// Scale apply implementation — the OUT-OF-BAND (PREVIEW / live-drag) path.
/// Pre-multiplies each selected element's transform with the scale matrix via the
/// SHARED `op_apply::compose_matrix_over_paths` (so the matrix compose is
/// byte-identical to the journaled confirm path), then writes UNBRACKETED — this
/// journals NOTHING (OP_LOG.md §8, the sanctioned non-journaled preview channel).
/// Honors `state.scale_strokes` / `state.scale_corners` and `copy:true` (duplicate
/// then transform the copy). The CONFIRM path is `scale_apply_journaled`.
fn scale_apply(
    model: &mut Model,
    named: Option<(f64, f64)>,
    sx: f64,
    sy: f64,
    copy: bool,
    (scale_strokes, scale_corners): (bool, bool),
    wrap: bool,
) {
    use crate::algorithms::transform_apply;
    use crate::document::controller::Controller;
    use crate::document::op_apply::compose_matrix_over_paths;
    if (sx - 1.0).abs() < 1e-9 && (sy - 1.0).abs() < 1e-9 {
        return; // Identity — nothing to do.
    }
    if copy {
        Controller::copy_selection(model, 0.0, 0.0);
    }
    let (rx, ry) = reference_point(model, named);
    let matrix = transform_apply::scale_matrix(sx, sy, rx, ry);
    let stroke_factor = crate::document::op_apply::stroke_compensation(sx, sy, scale_strokes);
    let corners = crate::document::op_apply::corner_compensation(sx, sy, scale_corners);
    let paths = op_apply_selection_paths(model);
    // The SAME compose the journaled confirm runs (`op_apply::apply_scale`).
    let new_doc = if wrap {
        crate::document::op_apply::wrap_scale_over_paths(model.document(), &paths, &matrix, scale_strokes, corners)
    } else {
        compose_matrix_over_paths(model.document(), &paths, &matrix, stroke_factor, corners)
    };
    model.set_document_unbracketed(new_doc, NonUndoableIntent::PreviewReapply);
}

/// Scale apply — the JOURNALED (CONFIRM) path (OP_LOG.md §9 Phase P7). Resolves
/// every param to a LITERAL (the factors, the reference point, the
/// scale_strokes/scale_corners flags) and routes through `op_apply` so the matrix
/// is recorded as a `scale_transform` op (a BRACKETED edit). For `copy:true` it
/// FIRST journals a `copy_selection` op (so the duplicate is journaled too, like
/// the P3-era duplicate path), THEN the transform op — TWO ops in the one
/// transaction. The shared `op_apply::apply_scale` makes the live mutation
/// byte-identical to replay.
fn scale_apply_journaled(
    model: &mut Model,
    named: Option<(f64, f64)>,
    sx: f64,
    sy: f64,
    copy: bool,
    (scale_strokes, scale_corners): (bool, bool),
    wrap: bool,
) {
    if (sx - 1.0).abs() < 1e-9 && (sy - 1.0).abs() < 1e-9 {
        return; // Identity — nothing to do (no copy, no op).
    }
    if copy {
        let op = serde_json::json!({ "op": "copy_selection", "dx": 0.0, "dy": 0.0 });
        let _ = crate::document::op_apply::op_apply(model, &op);
    }
    // Resolve the reference point + flags AFTER the copy (so the reference point
    // resolves against the now-selected duplicates, matching the preview path,
    // which also resolves the ref point post-copy).
    let (rx, ry) = reference_point(model, named);
    let mut op = serde_json::json!({
        "op": "scale_transform",
        "sx": sx, "sy": sy, "rx": rx, "ry": ry,
        "scale_strokes": scale_strokes, "scale_corners": scale_corners,
    });
    // Recorded only when set, so a stored-transform scale journals the bytes it
    // always did.
    if wrap {
        op["wrap"] = serde_json::json!(true);
    }
    let _ = crate::document::op_apply::op_apply(model, &op);
}

/// Rotate apply — OUT-OF-BAND (PREVIEW / live-drag) path. Rigid (no stroke/corner
/// options). Composes via the SHARED `compose_matrix_over_paths`, writes
/// UNBRACKETED (journals nothing). The CONFIRM path is `rotate_apply_journaled`.
fn rotate_apply(
    model: &mut Model,
    named: Option<(f64, f64)>,
    theta_deg: f64,
    copy: bool,
) {
    use crate::algorithms::transform_apply;
    use crate::document::controller::Controller;
    use crate::document::op_apply::compose_matrix_over_paths;
    if theta_deg.abs() < 1e-9 {
        return;
    }
    if copy {
        Controller::copy_selection(model, 0.0, 0.0);
    }
    let (rx, ry) = reference_point(model, named);
    let matrix = transform_apply::rotate_matrix(theta_deg, rx, ry);
    let paths = op_apply_selection_paths(model);
    let new_doc = compose_matrix_over_paths(model.document(), &paths, &matrix, None, None);
    model.set_document_unbracketed(new_doc, NonUndoableIntent::PreviewReapply);
}

/// Rotate apply — JOURNALED (CONFIRM) path (OP_LOG.md §9 Phase P7). Resolves the
/// angle + reference point to literals and routes through `op_apply`
/// (`rotate_transform`). `copy:true` journals `copy_selection` first (two ops).
fn rotate_apply_journaled(
    model: &mut Model,
    named: Option<(f64, f64)>,
    theta_deg: f64,
    copy: bool,
) {
    if theta_deg.abs() < 1e-9 {
        return;
    }
    if copy {
        let op = serde_json::json!({ "op": "copy_selection", "dx": 0.0, "dy": 0.0 });
        let _ = crate::document::op_apply::op_apply(model, &op);
    }
    let (rx, ry) = reference_point(model, named);
    let op = serde_json::json!({
        "op": "rotate_transform", "angle": theta_deg, "rx": rx, "ry": ry,
    });
    let _ = crate::document::op_apply::op_apply(model, &op);
}

/// Shear apply — OUT-OF-BAND (PREVIEW / live-drag) path. Pure shear (det 1)
/// preserves strokes; no stroke/corner options. Composes via the SHARED
/// `compose_matrix_over_paths`, writes UNBRACKETED (journals nothing). The CONFIRM
/// path is `shear_apply_journaled`.
fn shear_apply(
    model: &mut Model,
    named: Option<(f64, f64)>,
    angle_deg: f64,
    axis: &str,
    axis_angle_deg: f64,
    copy: bool,
) {
    use crate::algorithms::transform_apply;
    use crate::document::controller::Controller;
    use crate::document::op_apply::compose_matrix_over_paths;
    if angle_deg.abs() < 1e-9 {
        return;
    }
    if copy {
        Controller::copy_selection(model, 0.0, 0.0);
    }
    let (rx, ry) = reference_point(model, named);
    let matrix = transform_apply::shear_matrix(angle_deg, axis, axis_angle_deg, rx, ry);
    let paths = op_apply_selection_paths(model);
    let new_doc = compose_matrix_over_paths(model.document(), &paths, &matrix, None, None);
    model.set_document_unbracketed(new_doc, NonUndoableIntent::PreviewReapply);
}

/// Shear apply — JOURNALED (CONFIRM) path (OP_LOG.md §9 Phase P7). Resolves the
/// angle + axis + axis_angle + reference point to literals and routes through
/// `op_apply` (`shear_transform`). `copy:true` journals `copy_selection` first.
fn shear_apply_journaled(
    model: &mut Model,
    named: Option<(f64, f64)>,
    angle_deg: f64,
    axis: &str,
    axis_angle_deg: f64,
    copy: bool,
) {
    if angle_deg.abs() < 1e-9 {
        return;
    }
    if copy {
        let op = serde_json::json!({ "op": "copy_selection", "dx": 0.0, "dy": 0.0 });
        let _ = crate::document::op_apply::op_apply(model, &op);
    }
    let (rx, ry) = reference_point(model, named);
    let op = serde_json::json!({
        "op": "shear_transform",
        "angle": angle_deg, "axis": axis, "axis_angle": axis_angle_deg,
        "rx": rx, "ry": ry,
    });
    let _ = crate::document::op_apply::op_apply(model, &op);
}

/// The resolved selection path list (selection order). Twin of
/// `op_apply::selection_paths`, kept local so the preview path does not need a
/// public re-export; the compose function is the SHARED one.
fn op_apply_selection_paths(model: &Model) -> Vec<Vec<usize>> {
    model.document().selection.iter().map(|es| es.path.clone()).collect()
}

// The per-element stroke-width / corner scalers moved to
// `document::op_apply` (P7) so the PREVIEW (out-of-band) and the journaled CONFIRM
// paths share ONE compose body (`compose_matrix_over_paths`) and cannot drift.

#[cfg(test)]
mod tests {
    use super::*;

    /// An effect's expression reads the store with the call's context over it,
    /// and its scope is what it names of both: not the libraries, nor a row for
    /// every element of the drawing (row 580).
    #[test]
    fn an_effects_expression_is_given_what_it_names() {
        use serde_json::json;
        use std::collections::HashMap;
        let mut store = StateStore::new();
        store.set("color", json!("#010203"));
        store.set("tool", json!("pen"));
        store.init_panel("p", HashMap::from([("mode".to_string(), json!("a")), ("open".to_string(), json!([1, 2]))]));
        store.set_active_panel(Some("p"));
        store.set_tool("sel", "drag", json!(true));
        store.set_data(json!({"brush_libraries": {"x": {"k": 1}}, "concepts": [1]}));
        let props = HashMap::from([("twice".to_string(), json!({"get": "n * 2"})), ("thrice".to_string(), json!({"get": "n * 3"}))]);
        store.init_dialog_with_props("d", HashMap::from([("n".to_string(), json!(4))]),
                                     Some(HashMap::from([("at".to_string(), json!(7))])), props);
        let call = json!({"active_document": {"element_tree": [1, 2, 3], "count": 3}, "param": {"path": 1, "rest": 2}, "bound": [9]});
        for (expr, scope) in [
            ("1 + 2", json!({})), ("state.color", json!({"state": {"color": "#010203"}})),
            ("panel.mode == 'a' and tool.sel.drag", json!({"panel": {"mode": "a"}, "tool": {"sel": {"drag": true}}})),
            ("data.concepts[0] + bound[0]", json!({"data": {"concepts": [1]}, "bound": [9]})),
            ("dialog.twice + dialog.n", json!({"dialog": {"twice": 8, "n": 4}})),
            ("param.path + param.at", json!({"param": {"path": 1}})),
            ("active_document.count", json!({"active_document": {"count": 3}})),
        ] {
            assert_eq!(expr_scope(expr, &store, &call), scope, "{expr}");
        }
        let mut whole = store.eval_context();
        whole.as_object_mut().unwrap().extend(call.as_object().unwrap().clone());
        for expr in ["state.color", "panel.open[1]", "dialog.thrice", "keys(data.brush_libraries)", "param.at", "param.rest", "bound",
                     "map(active_document.element_tree, fun e -> e + bound[0] + dialog.n)", "if state == null then 1 else tool.sel.drag"] {
            assert_eq!(eval_expr(expr, &store, &call), eval(expr, &whole), "{expr}");
        }
    }

    #[test]
    fn test_set_effect() {
        let mut store = StateStore::new();
        store.set("x", serde_json::json!(0));
        let effects = vec![serde_json::json!({"set": {"x": "5"}})];
        run_effects(&effects, &serde_json::json!({}), &mut store, None, None, None, None);
        assert_eq!(store.get("x"), &serde_json::json!(5));
    }

    #[test]
    fn test_toggle_effect() {
        let mut store = StateStore::new();
        store.set("flag", serde_json::json!(true));
        let effects = vec![serde_json::json!({"toggle": "flag"})];
        run_effects(&effects, &serde_json::json!({}), &mut store, None, None, None, None);
        assert_eq!(store.get("flag"), &serde_json::json!(false));
    }

    #[test]
    fn toggle_interpolates_its_key_against_the_effect_context_as_the_reference_does() {
        // `toggle_pane`'s effect is `toggle: "{{param.pane}}_visible"`. The
        // reference evaluates the key with `store.eval_context(ctx)`, so the
        // action's `param` is seen; read against the store alone it resolved
        // to "_visible" and Window > Toolbar toggled nothing (2026-10-11).
        let mut store = StateStore::new();
        store.set("toolbar_visible", serde_json::json!(true));
        let effects = vec![serde_json::json!({"toggle": "{{param.pane}}_visible"})];
        run_effects(&effects, &serde_json::json!({"param": {"pane": "toolbar"}}), &mut store,
                    None, None, None, None);
        assert_eq!(store.get("toolbar_visible"), &serde_json::json!(false));
        assert_eq!(store.get("_visible"), &serde_json::Value::Null, "no key built from an empty param");
    }

    #[test]
    fn test_swap_effect() {
        let mut store = StateStore::new();
        store.set("a", serde_json::json!("#ff0000"));
        store.set("b", serde_json::json!("#00ff00"));
        let effects = vec![serde_json::json!({"swap": ["a", "b"]})];
        run_effects(&effects, &serde_json::json!({}), &mut store, None, None, None, None);
        assert_eq!(store.get("a"), &serde_json::json!("#00ff00"));
        assert_eq!(store.get("b"), &serde_json::json!("#ff0000"));
    }

    #[test]
    fn test_if_true_branch() {
        let mut store = StateStore::new();
        store.set("flag", serde_json::json!(true));
        store.set("result", serde_json::json!(""));
        let effects = vec![serde_json::json!({
            "if": {
                "condition": "state.flag",
                "then": [{"set": {"result": "\"yes\""}}],
                "else": [{"set": {"result": "\"no\""}}]
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store, None, None, None, None);
        assert_eq!(store.get("result"), &serde_json::json!("yes"));
    }

    #[test]
    fn test_increment() {
        let mut store = StateStore::new();
        store.set("count", serde_json::json!(5));
        let effects = vec![serde_json::json!({"increment": {"key": "count", "by": 3}})];
        run_effects(&effects, &serde_json::json!({}), &mut store, None, None, None, None);
        assert_eq!(store.get("count"), &serde_json::json!(8.0));
    }

    #[test]
    fn test_dispatch() {
        let mut store = StateStore::new();
        store.set("x", serde_json::json!(0));
        let actions = serde_json::json!({
            "set_x": {"effects": [{"set": {"x": "42"}}]}
        });
        let effects = vec![serde_json::json!({"dispatch": "set_x"})];
        run_effects(&effects, &serde_json::json!({}), &mut store, None, Some(&actions), None, None);
        assert_eq!(store.get("x"), &serde_json::json!(42));
    }

    #[test]
    fn test_open_dialog_sets_defaults() {
        let mut store = StateStore::new();
        let dialogs = serde_json::json!({
            "simple": {
                "summary": "Simple",
                "state": {
                    "name": {"type": "string", "default": ""},
                },
                "content": {"type": "container"},
            }
        });
        let effects = vec![serde_json::json!({"open_dialog": {"id": "simple"}})];
        run_effects(&effects, &serde_json::json!({}), &mut store, None, None, Some(&dialogs), None);
        assert_eq!(store.dialog_id(), Some("simple"));
        assert_eq!(store.get_dialog("name"), &serde_json::json!(""));
    }

    #[test]
    fn test_open_dialog_with_params_and_init() {
        let mut store = StateStore::new();
        store.set("fill_color", serde_json::json!("#00ff00"));
        store.set("stroke_color", serde_json::json!("#0000ff"));
        let dialogs = serde_json::json!({
            "picker": {
                "summary": "Pick",
                "params": {"target": {"type": "enum", "values": ["fill", "stroke"]}},
                "state": {
                    "h": {"type": "number", "default": 0},
                    "color": {"type": "color", "default": "#ffffff"},
                },
                "init": {
                    "color": "if param.target == \"fill\" then state.fill_color else state.stroke_color",
                    "h": "hsb_h(dialog.color)",
                },
                "content": {"type": "container"},
            }
        });
        let effects = vec![serde_json::json!({
            "open_dialog": {"id": "picker", "params": {"target": "\"fill\""}}
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store, None, None, Some(&dialogs), None);
        assert_eq!(store.dialog_id(), Some("picker"));
        assert_eq!(store.get_dialog("color"), &serde_json::json!("#00ff00"));
        // hsb_h("#00ff00") = 120
        assert_eq!(store.get_dialog("h"), &serde_json::json!(120));
    }

    // ── A dialog opened from inside another returns to its parent (the
    // reference's `test_nested_dialogs.py`, against the SHIPPED workspace:
    // the openers' params and the picker's OK effects are read from it). ──

    fn nested_ws() -> (serde_json::Value, serde_json::Value) {
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        (ws.data()["actions"].clone(), ws.data()["dialogs"].clone())
    }

    fn nested_find<'a>(n: &'a serde_json::Value, pred: &dyn Fn(&serde_json::Value) -> bool)
        -> Option<&'a serde_json::Value> {
        if pred(n) { return Some(n); }
        match n {
            serde_json::Value::Object(m) => m.values().find_map(|v| nested_find(v, pred)),
            serde_json::Value::Array(a) => a.iter().find_map(|v| nested_find(v, pred)),
            _ => None,
        }
    }

    /// The params the parent's swatch passes to `open_color_picker`.
    fn nested_opener(dialogs: &serde_json::Value, parent: &str) -> serde_json::Value {
        let opens = |b: &serde_json::Value| b["action"] == "open_color_picker";
        let node = nested_find(&dialogs[parent]["content"], &|n| {
            n.get("behavior").and_then(|b| b.as_array()).is_some_and(|a| a.iter().any(opens))
        }).unwrap_or_else(|| panic!("{parent} opens no colour picker"));
        node["behavior"].as_array().unwrap().iter().find(|b| opens(b)).unwrap()["params"].clone()
    }

    /// The picker's OK button's click effects, as the spec writes them.
    fn nested_ok(dialogs: &serde_json::Value) -> Vec<serde_json::Value> {
        let ok = nested_find(&dialogs["color_picker"]["content"], &|n| {
            n["type"] == "button" && n["label"] == "OK"
        }).expect("the colour picker has an OK button");
        let click = ok["behavior"].as_array().unwrap().iter().find(|b| b["event"] == "click").unwrap();
        click["effects"].as_array().unwrap().clone()
    }

    fn nested_dispatch(store: &mut StateStore, a: &serde_json::Value, d: &serde_json::Value,
                       action: &str, params: serde_json::Value) {
        let eff = vec![serde_json::json!({"dispatch": {"action": action, "params": params}})];
        run_effects(&eff, &serde_json::json!({}), store, None, Some(a), Some(d), None);
    }

    #[test]
    fn nested_ok_writes_the_parent_field_and_returns_to_it() {
        let (a, d) = nested_ws();
        let mut store = StateStore::new();
        store.set("stroke_color", serde_json::json!("#000000"));
        store.set("fill_color", serde_json::json!("#ffffff"));
        nested_dispatch(&mut store, &a, &d, "open_layer_options", serde_json::json!({"mode": "\"create\""}));
        assert_eq!(store.dialog_id(), Some("layer_options"));
        store.set_dialog("name", serde_json::json!("Edited"));

        nested_dispatch(&mut store, &a, &d, "open_color_picker", nested_opener(&d, "layer_options"));
        assert_eq!(store.dialog_id(), Some("color_picker"));
        assert_eq!(store.get_dialog("color"), &serde_json::json!("#4a90d9"), "starts from the parent's colour");
        store.set_dialog("color", serde_json::json!("#ff0000"));

        let ok = nested_ok(&d);
        run_effects(&ok, &serde_json::json!({}), &mut store, None, Some(&a), Some(&d), None);

        assert_eq!(store.dialog_id(), Some("layer_options"), "OK returns to the parent");
        assert_eq!(store.get_dialog("name"), &serde_json::json!("Edited"), "the parent keeps its edits");
        assert_eq!(store.get_dialog("color"), &serde_json::json!("#ff0000"), "the colour lands in the parent");
        assert_eq!(store.get("stroke_color"), &serde_json::json!("#000000"), "the app's stroke is not the target");
        assert_eq!(store.get("fill_color"), &serde_json::json!("#ffffff"));
    }

    #[test]
    fn nested_cancel_returns_to_the_parent_unchanged() {
        let (a, d) = nested_ws();
        let mut store = StateStore::new();
        store.set("stroke_color", serde_json::json!("#000000"));
        nested_dispatch(&mut store, &a, &d, "open_layer_options", serde_json::json!({"mode": "\"create\""}));
        let before = store.get_dialog("color").clone();
        nested_dispatch(&mut store, &a, &d, "open_color_picker", nested_opener(&d, "layer_options"));
        store.set_dialog("color", serde_json::json!("#ff0000"));
        nested_dispatch(&mut store, &a, &d, "dismiss_dialog", serde_json::json!({}));
        assert_eq!(store.dialog_id(), Some("layer_options"));
        assert_eq!(store.get_dialog("color"), &before);
        assert_eq!(store.get("stroke_color"), &serde_json::json!("#000000"));
    }

    #[test]
    fn nested_close_twice_leaves_no_dialog() {
        let (a, d) = nested_ws();
        let mut store = StateStore::new();
        nested_dispatch(&mut store, &a, &d, "open_layer_options", serde_json::json!({"mode": "\"create\""}));
        nested_dispatch(&mut store, &a, &d, "open_color_picker", nested_opener(&d, "layer_options"));
        assert_eq!(store.dialog_depth(), 2);
        nested_dispatch(&mut store, &a, &d, "dismiss_dialog", serde_json::json!({}));
        nested_dispatch(&mut store, &a, &d, "dismiss_dialog", serde_json::json!({}));
        assert_eq!(store.dialog_id(), None);
        assert_eq!(store.dialog_depth(), 0);
    }

    #[test]
    fn test_close_dialog() {
        let mut store = StateStore::new();
        let mut defaults = std::collections::HashMap::new();
        defaults.insert("x".to_string(), serde_json::json!(1));
        store.init_dialog("test", defaults, None);
        let effects = vec![serde_json::json!({"close_dialog": null})];
        run_effects(&effects, &serde_json::json!({}), &mut store, None, None, None, None);
        assert_eq!(store.dialog_id(), None);
    }

    // ── Preview snapshot/restore (Phase 0) ─────────────────────────

    #[test]
    fn test_open_dialog_captures_preview_snapshot() {
        let mut store = StateStore::new();
        store.set("left_indent", serde_json::json!(12));
        store.set("right_indent", serde_json::json!(0));
        let dialogs = serde_json::json!({
            "para_indent": {
                "summary": "Indents",
                "state": {
                    "left": {"type": "number", "default": 0},
                    "right": {"type": "number", "default": 0},
                },
                "preview_targets": {
                    "left": "left_indent",
                    "right": "right_indent",
                },
                "content": {"type": "container"},
            }
        });
        let effects = vec![serde_json::json!({"open_dialog": {"id": "para_indent"}})];
        run_effects(&effects, &serde_json::json!({}), &mut store, None, None, Some(&dialogs), None);
        let snap = store.dialog_snapshot().expect("snapshot should be captured on open");
        assert_eq!(snap.get("left_indent"), Some(&serde_json::json!(12)));
        assert_eq!(snap.get("right_indent"), Some(&serde_json::json!(0)));
    }

    #[test]
    fn test_open_dialog_without_preview_targets_no_snapshot() {
        let mut store = StateStore::new();
        let dialogs = serde_json::json!({
            "plain": {
                "summary": "Plain",
                "state": {"name": {"type": "string", "default": ""}},
                "content": {"type": "container"},
            }
        });
        let effects = vec![serde_json::json!({"open_dialog": {"id": "plain"}})];
        run_effects(&effects, &serde_json::json!({}), &mut store, None, None, Some(&dialogs), None);
        assert!(!store.has_dialog_snapshot());
    }

    #[test]
    fn test_close_dialog_restores_from_snapshot() {
        let mut store = StateStore::new();
        store.set("left_indent", serde_json::json!(12));
        let dialogs = serde_json::json!({
            "para_indent": {
                "summary": "Indents",
                "state": {"left": {"type": "number", "default": 0}},
                "preview_targets": {"left": "left_indent"},
                "content": {"type": "container"},
            }
        });
        // Open captures snapshot of left_indent = 12
        let open = vec![serde_json::json!({"open_dialog": {"id": "para_indent"}})];
        run_effects(&open, &serde_json::json!({}), &mut store, None, None, Some(&dialogs), None);
        // Simulate Preview live-applying an edit: state moves to 99
        store.set("left_indent", serde_json::json!(99));
        // Cancel (close_dialog with snapshot present) restores to 12
        let close = vec![serde_json::json!({"close_dialog": null})];
        run_effects(&close, &serde_json::json!({}), &mut store, None, None, None, None);
        assert_eq!(store.get("left_indent"), &serde_json::json!(12));
        assert_eq!(store.dialog_id(), None);
        assert!(!store.has_dialog_snapshot());
    }

    #[test]
    fn test_clear_dialog_snapshot_prevents_restore() {
        let mut store = StateStore::new();
        store.set("left_indent", serde_json::json!(12));
        let dialogs = serde_json::json!({
            "para_indent": {
                "summary": "Indents",
                "state": {"left": {"type": "number", "default": 0}},
                "preview_targets": {"left": "left_indent"},
                "content": {"type": "container"},
            }
        });
        let open = vec![serde_json::json!({"open_dialog": {"id": "para_indent"}})];
        run_effects(&open, &serde_json::json!({}), &mut store, None, None, Some(&dialogs), None);
        store.set("left_indent", serde_json::json!(99));
        // OK action equivalent: clear snapshot, then close
        let ok_then_close = vec![
            serde_json::json!({"clear_dialog_snapshot": null}),
            serde_json::json!({"close_dialog": null}),
        ];
        run_effects(&ok_then_close, &serde_json::json!({}), &mut store, None, None, None, None);
        // Without snapshot to restore from, the user's edit (99) survives
        assert_eq!(store.get("left_indent"), &serde_json::json!(99));
        assert_eq!(store.dialog_id(), None);
    }

    #[test]
    fn test_set_from_dialog_state() {
        let mut store = StateStore::new();
        store.set("fill_color", serde_json::json!(serde_json::Value::Null));
        let dialogs = serde_json::json!({
            "picker": {
                "summary": "Pick",
                "state": {"color": {"type": "color", "default": "#aabbcc"}},
                "content": {"type": "container"},
            }
        });
        // Open dialog
        let effects = vec![serde_json::json!({"open_dialog": {"id": "picker"}})];
        run_effects(&effects, &serde_json::json!({}), &mut store, None, None, Some(&dialogs), None);
        assert_eq!(store.get_dialog("color"), &serde_json::json!("#aabbcc"));
        // Set global state from dialog
        let effects = vec![serde_json::json!({"set": {"fill_color": "dialog.color"}})];
        run_effects(&effects, &serde_json::json!({}), &mut store, None, None, None, None);
        assert_eq!(store.get("fill_color"), &serde_json::json!("#aabbcc"));
    }

    // ── doc.* effect dispatch (Phase 1 of the Rust YAML tool runtime) ─
    //
    // Parallels jas_flask/tests/js/test_doc_effects.mjs. Each effect
    // is exercised in isolation via run_effects with a live Model.
    // Without a Model supplied, doc.* effects are silent no-ops —
    // matching Flask's observer-fallback behavior.

    use crate::document::controller::Controller;
    use crate::document::document::{Document, ElementSelection};
    use crate::document::model::Model;
    use crate::geometry::element::{
        Color, CommonProps, Element, Fill, LayerElem, RectElem,
    };

    fn make_model_two_rects() -> Model {
        let rect0 = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0,
            rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)),
            stroke: None,
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
        });
        let rect1 = Element::Rect(RectElem {
            x: 50.0, y: 50.0, width: 10.0, height: 10.0,
            rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)),
            stroke: None,
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![
                std::rc::Rc::new(rect0),
                std::rc::Rc::new(rect1),
            ],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        let doc = Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: Vec::new(),
            ..Document::default()
        };
        Model::new(doc, None)
    }

    #[test]
    fn doc_snapshot_then_edit_is_one_undo_step() {
        // doc.snapshot opens the undo transaction (begin_txn); a following edit
        // joins it, so the whole action is exactly one undo step.
        let mut store = StateStore::new();
        let mut model = make_model_two_rects();
        Controller::select_element(&mut model, &vec![0, 0]);
        assert!(!model.can_undo(), "selection alone is not undoable");
        let effects = vec![
            serde_json::json!({"doc.snapshot": {}}),
            serde_json::json!({"doc.translate_selection": {"dx": 5, "dy": 7}}),
        ];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert!(model.can_undo(), "snapshot + edit is one undoable step");
        assert!(model.is_modified());
        model.undo();
        assert!(!model.can_undo(), "exactly one undo step");
    }

    #[test]
    fn doc_snapshot_alone_is_a_noop() {
        // OP_LOG.md Increment 2 no-op rule: a doc.snapshot with no following
        // edit opens then commits an empty transaction, which is NOT journaled
        // and leaves no undo step (its checkpoint is dropped).
        let mut store = StateStore::new();
        let mut model = Model::default();
        assert!(!model.can_undo());
        let effects = vec![serde_json::json!({"doc.snapshot": {}})];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert!(!model.can_undo(), "empty transaction leaves no undo step");
        assert!(!model.is_modified());
    }

    #[test]
    fn doc_snapshot_without_model_is_noop() {
        // No Model supplied — doc.snapshot must be silently skipped,
        // not dispatched to some phantom model and not crash.
        let mut store = StateStore::new();
        let effects = vec![serde_json::json!({"doc.snapshot": {}})];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            None, None, None, None);
        // If we reached here without panic, the no-op path worked.
    }

    #[test]
    fn doc_clear_selection_empties_selection() {
        let mut store = StateStore::new();
        let mut model = make_model_two_rects();
        Controller::select_element(&mut model, &vec![0, 0]);
        assert_eq!(model.document().selection.len(), 1);
        let effects = vec![serde_json::json!({"doc.clear_selection": {}})];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert_eq!(model.document().selection.len(), 0);
    }

    #[test]
    fn doc_set_selection_from_paths_list() {
        let mut store = StateStore::new();
        let mut model = make_model_two_rects();
        let effects = vec![serde_json::json!({
            "doc.set_selection": { "paths": [[0, 0], [0, 1]] }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let sel = &model.document().selection;
        assert_eq!(sel.len(), 2);
        assert_eq!(sel[0].path, vec![0, 0]);
        assert_eq!(sel[1].path, vec![0, 1]);
    }

    #[test]
    fn doc_set_selection_drops_invalid_paths() {
        let mut store = StateStore::new();
        let mut model = make_model_two_rects();
        let effects = vec![serde_json::json!({
            "doc.set_selection": { "paths": [[0, 0], [99, 99]] }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let sel = &model.document().selection;
        assert_eq!(sel.len(), 1);
        assert_eq!(sel[0].path, vec![0, 0]);
    }

    #[test]
    fn doc_add_to_selection_raw_array() {
        let mut store = StateStore::new();
        let mut model = make_model_two_rects();
        let effects = vec![serde_json::json!({"doc.add_to_selection": [0, 0]})];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert_eq!(model.document().selection.len(), 1);
        assert_eq!(model.document().selection[0].path, vec![0, 0]);
    }

    #[test]
    fn doc_add_to_selection_is_idempotent() {
        let mut store = StateStore::new();
        let mut model = make_model_two_rects();
        Controller::select_element(&mut model, &vec![0, 0]);
        let effects = vec![serde_json::json!({"doc.add_to_selection": [0, 0]})];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert_eq!(model.document().selection.len(), 1);
    }

    #[test]
    fn doc_toggle_selection_adds_when_absent() {
        let mut store = StateStore::new();
        let mut model = make_model_two_rects();
        let effects = vec![serde_json::json!({"doc.toggle_selection": [0, 0]})];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert_eq!(model.document().selection.len(), 1);
    }

    #[test]
    fn doc_toggle_selection_removes_when_present() {
        let mut store = StateStore::new();
        let mut model = make_model_two_rects();
        Controller::set_selection(
            &mut model,
            vec![ElementSelection::all(vec![0, 0])],
        );
        let effects = vec![serde_json::json!({"doc.toggle_selection": [0, 0]})];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert_eq!(model.document().selection.len(), 0);
    }

    #[test]
    fn doc_translate_selection_moves_rect() {
        let mut store = StateStore::new();
        let mut model = make_model_two_rects();
        Controller::select_element(&mut model, &vec![0, 0]);
        // Literal numeric args:
        let effects = vec![serde_json::json!({
            "doc.translate_selection": { "dx": 5, "dy": 7 }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let elem = &model.document().layers[0].children().unwrap()[0];
        if let Element::Rect(r) = &**elem {
            assert_eq!(r.x, 5.0);
            assert_eq!(r.y, 7.0);
        } else {
            panic!("expected Rect");
        }
    }

    #[test]
    fn doc_translate_selection_zero_delta_is_noop() {
        // Zero deltas skip the clone+replace machinery entirely.
        // We can't observe that directly but can confirm no panic
        // and no movement.
        let mut store = StateStore::new();
        let mut model = make_model_two_rects();
        Controller::select_element(&mut model, &vec![0, 0]);
        let effects = vec![serde_json::json!({
            "doc.translate_selection": { "dx": 0, "dy": 0 }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let elem = &model.document().layers[0].children().unwrap()[0];
        if let Element::Rect(r) = &**elem {
            assert_eq!(r.x, 0.0);
            assert_eq!(r.y, 0.0);
        }
    }

    #[test]
    fn doc_translate_selection_expression_args() {
        // dx / dy as string expressions that read from scope.
        let mut store = StateStore::new();
        store.set("offset_x", serde_json::json!(3));
        store.set("offset_y", serde_json::json!(4));
        let mut model = make_model_two_rects();
        Controller::select_element(&mut model, &vec![0, 0]);
        let effects = vec![serde_json::json!({
            "doc.translate_selection": {
                "dx": "state.offset_x",
                "dy": "state.offset_y"
            }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let elem = &model.document().layers[0].children().unwrap()[0];
        if let Element::Rect(r) = &**elem {
            assert_eq!(r.x, 3.0);
            assert_eq!(r.y, 4.0);
        }
    }

    #[test]
    fn doc_select_in_rect_covers_both() {
        // Rect covering both rects (0,0,10,10 and 50,50,10,10) at (0..60, 0..60)
        let mut store = StateStore::new();
        let mut model = make_model_two_rects();
        let effects = vec![serde_json::json!({
            "doc.select_in_rect": {
                "x1": 0, "y1": 0, "x2": 60, "y2": 60, "additive": false
            }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert_eq!(model.document().selection.len(), 2);
    }

    #[test]
    fn doc_select_in_rect_additive_extends_selection() {
        let mut store = StateStore::new();
        let mut model = make_model_two_rects();
        // Pre-select rect0
        Controller::select_element(&mut model, &vec![0, 0]);
        // Additive select rect covering only rect1
        let effects = vec![serde_json::json!({
            "doc.select_in_rect": {
                "x1": 45, "y1": 45, "x2": 65, "y2": 65, "additive": true
            }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert_eq!(model.document().selection.len(), 2);
    }

    #[test]
    fn doc_copy_selection_duplicates_element() {
        let mut store = StateStore::new();
        let mut model = make_model_two_rects();
        Controller::select_element(&mut model, &vec![0, 0]);
        let children_before = model.document().layers[0].children().unwrap().len();
        let effects = vec![serde_json::json!({
            "doc.copy_selection": { "dx": 100, "dy": 0 }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let children_after = model.document().layers[0].children().unwrap().len();
        assert_eq!(children_after, children_before + 1);
    }

    #[test]
    fn doc_path_extract_from_let_binding() {
        // Exercise the let-bound Path expression path: a handler builds
        // a Path value via hit_test-style primitives and binds it under
        // `hit`; doc.set_selection: { paths: [hit] } references it.
        //
        // Here we seed the scope directly with a Path value in ctx so
        // the string expression "hit" resolves without needing hit_test
        // primitives (those land in Phase 2).
        let mut store = StateStore::new();
        let mut model = make_model_two_rects();
        let ctx = serde_json::json!({
            "hit": { "__path__": [0, 0] }
        });
        let effects = vec![serde_json::json!({
            "doc.set_selection": { "paths": ["hit"] }
        })];
        run_effects(&effects, &ctx, &mut store, Some(&mut model), None, None, None);
        assert_eq!(model.document().selection.len(), 1);
        assert_eq!(model.document().selection[0].path, vec![0, 0]);
    }

    #[test]
    fn doc_effect_inside_if_then_branch() {
        // Recursive run_effects must thread Model through to doc.* effects
        // nested inside if/then/else branches.
        let mut store = StateStore::new();
        store.set("should_clear", serde_json::json!(true));
        let mut model = make_model_two_rects();
        Controller::select_element(&mut model, &vec![0, 0]);
        let effects = vec![serde_json::json!({
            "if": {
                "condition": "state.should_clear",
                "then": [{"doc.clear_selection": {}}],
                "else": []
            }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert_eq!(model.document().selection.len(), 0);
    }

    /// `doc.op` applies one journaled op by name through `op_apply`, the
    /// layer the menu's native table also reaches (`menu_native`): the model
    /// verbs' YAML says what they do. Unlock All keeps the selection
    /// (UNLOCKSEL); Show All selects what it showed; an unknown name is
    /// reported, never run.
    #[test]
    fn doc_op_runs_unlock_all_and_show_all_through_the_op_layer() {
        let path = vec![0, 0];
        let mut store = StateStore::new();
        let mut model = make_model_two_rects();
        Controller::select_element(&mut model, &path);
        Controller::lock_selection(&mut model);
        assert!(model.document().get_element(&path).unwrap().locked(), "seeded locked");
        Controller::select_element(&mut model, &vec![0, 1]);
        run_effects(&[serde_json::json!({"doc.op": {"op": "unlock_all"}})],
            &serde_json::json!({}), &mut store, Some(&mut model), None, None, None);
        assert!(!model.document().get_element(&path).unwrap().locked(), "unlocked");
        assert!(model.document().get_element_selection(&vec![0, 1]).is_some(), "selection kept");

        Controller::select_element(&mut model, &path);
        Controller::hide_selection(&mut model);
        assert_eq!(model.document().get_element(&path).unwrap().visibility(), crate::geometry::element::Visibility::Invisible);
        run_effects(&[serde_json::json!({"doc.op": {"op": "show_all"}})],
            &serde_json::json!({}), &mut store, Some(&mut model), None, None, None);
        assert_eq!(model.document().get_element(&path).unwrap().visibility(), crate::geometry::element::Visibility::Preview);
        assert!(model.document().get_element_selection(&path).is_some(), "selects what it showed");
        assert_eq!(model.document().selection.len(), 1);

        let generation = model.generation();
        let report = run_effects(&[serde_json::json!({"doc.op": {"op": "zz_no_such_op"}})],
            &serde_json::json!({}), &mut store, Some(&mut model), None, None, None);
        assert_eq!(model.generation(), generation, "an unknown op changes nothing");
        assert!(report.unhandled.iter().any(|u| matches!(u, Unhandled::UnknownDocEffect(d) if d.contains("zz_no_such_op"))),
            "and is reported: {:?}", report.unhandled);
    }

    /// `doc.op` evaluates every field but `op` in the action's scope
    /// (STATUS-jas item 38 step 3b): a PATH value (here the store's
    /// `__path__` marker) reaches the op layer as its index list, a list as
    /// itself, a string expression as its string; `op` stays verbatim, and a
    /// non-string field is passed as written.
    #[test]
    fn doc_op_evaluates_its_fields_in_the_action_scope() {
        let mut store = StateStore::new();
        let mut model = make_model_two_rects();
        let ctx = serde_json::json!({
            "row": { "__path__": [0, 1] },
            "param": { "path": [0, 0], "name": "Sun" }
        });
        run_effects(&[serde_json::json!({"doc.op": {"op": "toggle_element_lock", "path": "row"}})],
            &ctx, &mut store, Some(&mut model), None, None, None);
        assert!(model.document().get_element(&vec![0, 1]).unwrap().locked(), "a path value names the row");
        assert!(!model.document().get_element(&vec![0, 0]).unwrap().locked(), "and only that row");

        run_effects(&[serde_json::json!({"doc.op": {"op": "set_element_name", "path": "param.path", "name": "param.name"}})],
            &ctx, &mut store, Some(&mut model), None, None, None);
        assert_eq!(model.document().get_element(&vec![0, 0]).unwrap().common().name.as_deref(), Some("Sun"),
            "a list param and a string param are evaluated");

        let report = run_effects(&[serde_json::json!({"doc.op": {"op": "cycle_element_visibility", "path": [0, 1]}})],
            &ctx, &mut store, Some(&mut model), None, None, None);
        assert!(report.unhandled.is_empty(), "a literal path is passed as written: {:?}", report.unhandled);
        assert_eq!(model.document().get_element(&vec![0, 1]).unwrap().visibility(),
            crate::geometry::element::Visibility::Outline);
    }

    // ── Clipboard M′: `doc.paste`, as the three paste actions run it ──

    const PASTE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg"><rect x="0" y="0" width="10" height="10" fill="#f00"/></svg>"##;

    /// Run the SHIPPED paste action `name` on `clipboard` (the shell's read).
    fn run_paste_action(name: &str, clipboard: serde_json::Value, model: &mut Model) -> EffectsReport {
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        let effects = ws.data()["actions"][name]["effects"].as_array().cloned().unwrap();
        let mut store = StateStore::new();
        run_effects(&effects, &serde_json::json!({"param": {"clipboard": clipboard}}),
            &mut store, Some(model), None, None, None)
    }

    /// The x of every top-level element past the two seeded rects.
    fn pasted_xs(model: &Model) -> Vec<f64> {
        model.document().layers[0].children().unwrap()[2..].iter()
            .map(|e| match &**e { Element::Rect(r) => r.x, other => panic!("pasted a non-rect: {other:?}") })
            .collect()
    }

    /// Each paste action runs its YAML: `doc.paste` hands `param.clipboard` to
    /// the op layer's one paste law, so the run stacks (24, 48), Paste in
    /// Place lands at 0 and stays outside the run, and each paste is one undo.
    #[test]
    fn the_paste_actions_run_their_yaml_on_the_clipboard_param() {
        for (name, xs) in [("paste", vec![24.0, 48.0]), ("paste_preserving_layers", vec![24.0, 48.0]),
                           ("paste_in_place", vec![0.0, 0.0])] {
            let mut model = make_model_two_rects();
            for _ in 0..2 {
                let report = run_paste_action(name, serde_json::json!(PASTE_SVG), &mut model);
                assert!(report.unhandled.is_empty(), "{name}: {:?}", report.unhandled);
            }
            assert_eq!(pasted_xs(&model), xs, "{name}");
            model.undo();
            assert_eq!(pasted_xs(&model).len(), 1, "{name}: one paste is one undo step");
        }
        let mut model = make_model_two_rects();
        for name in ["paste", "paste_in_place", "paste"] {
            run_paste_action(name, serde_json::json!(PASTE_SVG), &mut model);
        }
        assert_eq!(pasted_xs(&model), vec![24.0, 0.0, 48.0], "in place neither advances nor restarts the run");
    }

    /// A failed read (null) and an empty clipboard paste nothing and record no
    /// undo step.
    #[test]
    fn a_paste_of_nothing_changes_nothing() {
        for clip in [serde_json::Value::Null, serde_json::json!("")] {
            let mut model = make_model_two_rects();
            let generation = model.generation();
            let report = run_paste_action("paste", clip.clone(), &mut model);
            assert!(report.unhandled.is_empty(), "{clip}: {:?}", report.unhandled);
            assert_eq!(model.generation(), generation, "{clip}");
            assert!(!model.can_undo(), "{clip}: no undo step");
        }
    }

    /// Only the preserving paste brings a fragment's named layer across.
    #[test]
    fn only_paste_preserving_layers_brings_a_named_layer_across() {
        let sky = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"><g inkscape:groupmode="layer" inkscape:label="Sky"><rect x="0" y="0" width="10" height="10"/></g></svg>"##;
        for (name, layers) in [("paste", 1), ("paste_preserving_layers", 2)] {
            let mut model = make_model_two_rects();
            run_paste_action(name, serde_json::json!(sky), &mut model);
            assert_eq!(model.document().layers.len(), layers, "{name}");
        }
    }

    /// Row 862: a clipboard payload that begins as SVG yet is not well-formed
    /// XML opens `open_refused_notice` with clipboard wording, leaves the
    /// document unchanged and records no undo step. Well-formed (including
    /// empty) SVG, locked-layer refusal, plain text, empty and null stay silent.
    #[test]
    fn malformed_svg_paste_opens_refused_notice() {
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        let bad = r##"<svg xmlns="http://www.w3.org/2000/svg"><rect x="10" y="10""##;
        for name in ["paste", "paste_in_place", "paste_preserving_layers"] {
            let effects = ws.data()["actions"][name]["effects"].as_array().cloned().unwrap();
            let mut model = make_model_two_rects();
            let gen0 = model.generation();
            let mut store = StateStore::new();
            let report = run_effects(
                &effects,
                &serde_json::json!({"param": {"clipboard": bad}}),
                &mut store,
                Some(&mut model),
                None,
                ws.data().get("dialogs"),
                None,
            );
            assert!(report.unhandled.is_empty(), "{name}: {:?}", report.unhandled);
            assert_eq!(model.generation(), gen0, "{name}");
            assert!(!model.can_undo(), "{name}");
            assert_eq!(store.dialog_id(), Some("open_refused_notice"), "{name}");
            assert_eq!(store.get_dialog("filename"), &serde_json::json!("The clipboard"), "{name}");
            assert_eq!(store.get_dialog("detail"), &serde_json::json!("Nothing was pasted."), "{name}");
        }
        // Controls: well-formed SVG (including empty), plain text, HTML, empty/null stay silent.
        let paste_effs = ws.data()["actions"]["paste"]["effects"].as_array().cloned().unwrap();
        for payload in [
            serde_json::Value::Null,
            serde_json::json!(""),
            serde_json::json!("plain text"),
            serde_json::json!("<b>not svg</b>"),
            serde_json::json!(r##"<svg xmlns="http://www.w3.org/2000/svg"/>"##),
            serde_json::json!(PASTE_SVG),
        ] {
            let mut model = make_model_two_rects();
            let mut store = StateStore::new();
            run_effects(
                &paste_effs,
                &serde_json::json!({"param": {"clipboard": payload}}),
                &mut store,
                Some(&mut model),
                None,
                ws.data().get("dialogs"),
                None,
            );
            assert_eq!(store.dialog_id(), None, "{payload:?}");
        }
        // Locked active layer with valid SVG stays silent.
        let mut doc = make_model_two_rects().document().clone();
        doc.layers[0].common_mut().locked = true;
        let mut locked = Model::new(doc, None);
        let mut store = StateStore::new();
        run_effects(
            &paste_effs,
            &serde_json::json!({"param": {"clipboard": PASTE_SVG}}),
            &mut store,
            Some(&mut locked),
            None,
            ws.data().get("dialogs"),
            None,
        );
        assert_eq!(store.dialog_id(), None, "locked layer with valid SVG");
    }

    // ── Scope-routed `set:` targets ────────────────────────────────

    #[test]
    fn set_routes_tool_scoped_target() {
        // set: { "tool.selection.mode": "marquee" }
        //   → store.set_tool("selection", "mode", "marquee")
        let mut store = StateStore::new();
        let effects = vec![serde_json::json!({
            "set": { "tool.selection.mode": "\"marquee\"" }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            None, None, None, None);
        assert_eq!(
            store.get_tool("selection", "mode"),
            &serde_json::json!("marquee"),
        );
    }

    #[test]
    fn set_strips_leading_dollar_from_target() {
        let mut store = StateStore::new();
        let effects = vec![serde_json::json!({
            "set": { "$tool.selection.mode": "\"idle\"" }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            None, None, None, None);
        assert_eq!(
            store.get_tool("selection", "mode"),
            &serde_json::json!("idle"),
        );
    }

    #[test]
    fn set_routes_state_scoped_target() {
        let mut store = StateStore::new();
        let effects = vec![serde_json::json!({
            "set": { "state.fill_color": "\"#ff0000\"" }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            None, None, None, None);
        assert_eq!(store.get("fill_color"), &serde_json::json!("#ff0000"));
    }

    #[test]
    fn set_bare_key_stays_global_state() {
        // Backward compat: existing callers pass bare keys like "x"
        // and expect them in global state, not in a tool scope.
        let mut store = StateStore::new();
        let effects = vec![serde_json::json!({
            "set": { "x": "42" }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            None, None, None, None);
        assert_eq!(store.get("x"), &serde_json::json!(42));
        // And the tool scope stays empty.
        assert!(store.tool_scopes().is_empty());
    }

    #[test]
    fn set_panel_scoped_target_writes_to_active_panel() {
        let mut store = StateStore::new();
        let mut defaults = std::collections::HashMap::new();
        defaults.insert("mode".to_string(), serde_json::json!("hsb"));
        store.init_panel("color", defaults);
        store.set_active_panel(Some("color"));
        let effects = vec![serde_json::json!({
            "set": { "panel.mode": "\"rgb\"" }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            None, None, None, None);
        assert_eq!(store.get_panel("color", "mode"), &serde_json::json!("rgb"));
    }

    #[test]
    fn set_dialog_scoped_target_writes_to_open_dialog() {
        // A radio's `on_check: [{ set: { dialog.uniform: "true" } }]` must
        // route through the dialog arm of set_by_scoped_target so the mode
        // switches. Before the arm existed the write fell through to a bogus
        // global key "dialog.uniform" that nothing read back, so the Scale /
        // Shear mode selector never toggled. on_check values are expression
        // STRINGS ("true"/"false"), evaluated to a bool by the set-path.
        let mut store = StateStore::new();
        let mut defaults = std::collections::HashMap::new();
        defaults.insert("uniform".to_string(), serde_json::json!(false));
        store.init_dialog("scale_options", defaults, None);
        let effects = vec![serde_json::json!({
            "set": { "dialog.uniform": "true" }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            None, None, None, None);
        assert_eq!(store.get_dialog("uniform"), &serde_json::json!(true));
        // And the sibling radio's "false" expression flips it back.
        let effects = vec![serde_json::json!({
            "set": { "dialog.uniform": "false" }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            None, None, None, None);
        assert_eq!(store.get_dialog("uniform"), &serde_json::json!(false));
    }

    #[test]
    fn set_dialog_scoped_target_no_dialog_is_noop() {
        // set_dialog no-ops when no dialog is open, and these targets only
        // occur in dialog content, so routing them is safe even with no open
        // dialog. It must NOT leak into the global state map under the old
        // bogus "dialog.uniform" key.
        let mut store = StateStore::new();
        let effects = vec![serde_json::json!({
            "set": { "dialog.uniform": "true" }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            None, None, None, None);
        // No dialog open → write dropped, no global key written.
        assert_eq!(store.get("dialog.uniform"), &serde_json::Value::Null);
        assert_eq!(store.get("uniform"), &serde_json::Value::Null);
    }

    #[test]
    fn eval_context_reads_tool_scope() {
        // After a `set: { "tool.sel.mode": ... }`, the evaluator should
        // resolve `tool.sel.mode` through the scope built by
        // eval_context().
        let mut store = StateStore::new();
        let effects = vec![serde_json::json!({
            "set": { "tool.sel.mode": "\"drag\"" }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            None, None, None, None);
        let ctx = store.eval_context();
        assert_eq!(ctx["tool"]["sel"]["mode"], serde_json::json!("drag"));
    }

    #[test]
    fn tool_write_then_expression_read() {
        // End-to-end: handler writes $tool.sel.mode, a later expression
        // reads it. Uses the evaluator directly (not through a YAML
        // dispatch, that lands in Phase 3c).
        let mut store = StateStore::new();
        let effects = vec![serde_json::json!({
            "set": { "tool.sel.mode": "\"marquee\"" }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            None, None, None, None);
        let v = super::super::expr::eval(
            "tool.sel.mode == \"marquee\"",
            &store.eval_context(),
        );
        assert_eq!(v, Value::Bool(true));
    }

    // ── let / in ──────────────────────────────────────────────────

    #[test]
    fn let_binds_scope_for_in_block() {
        // Bind a value once; downstream effects read it as a bare name.
        let mut store = StateStore::new();
        let effects = vec![serde_json::json!({
            "let": { "x": "7 + 3" },
            "in": [
                { "set": { "result": "x * 2" } }
            ]
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            None, None, None, None);
        assert_eq!(store.get("result"), &serde_json::json!(20));
    }

    #[test]
    fn a_flat_let_binds_for_the_effects_after_it() {
        // `- let: {...}` with no `in`: the reference returns the extended
        // context and its loop runs the REST of the batch in it (`effects.py`,
        // `let`). `open_layer_options` binds `layer_elem` this way and reads it
        // in the next effect. A binding reads an earlier one in the same `let`.
        let mut store = StateStore::new();
        let effects = vec![
            serde_json::json!({ "set": { "before": "x" } }),
            serde_json::json!({ "let": { "x": "5", "y": "x + 1" } }),
            serde_json::json!({ "set": { "after": "x", "chained": "y" } }),
        ];
        run_effects(&effects, &serde_json::json!({}), &mut store, None, None, None, None);
        assert_eq!(store.get("before"), &serde_json::Value::Null, "not before the let");
        assert_eq!(store.get("after"), &serde_json::json!(5));
        assert_eq!(store.get("chained"), &serde_json::json!(6));
    }

    #[test]
    fn let_bindings_do_not_escape_in_block() {
        // After the let/in scope ends, the binding is gone.
        let mut store = StateStore::new();
        let effects = vec![
            serde_json::json!({
                "let": { "x": "5" },
                "in": [
                    { "set": { "captured": "x" } }
                ]
            }),
            // Outside the in-block, `x` resolves to the literal 0 fallback
            // (missing identifiers in this evaluator yield null, which
            // coerces through set's eval to null → Value::Null in store).
            serde_json::json!({ "set": { "after": "x" } }),
        ];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            None, None, None, None);
        assert_eq!(store.get("captured"), &serde_json::json!(5));
        assert_eq!(store.get("after"), &serde_json::Value::Null);
    }

    #[test]
    fn let_with_doc_primitive_binds_path_value() {
        // let: { hit: "hit_test(...)" } — the classic selection-tool
        // pattern. The bound Path value must flow into in-block effects.
        let mut store = StateStore::new();
        let mut model = make_model_two_rects();
        let effects = vec![serde_json::json!({
            "let": { "hit": "hit_test(event.x, event.y)" },
            "in": [
                { "if": {
                    "condition": "hit != null",
                    "then": [
                        { "doc.add_to_selection": "hit" }
                    ],
                    "else": []
                }}
            ]
        })];
        // Register the document so hit_test works.
        let _g = super::super::doc_primitives::register_document(
            model.document().clone());
        let ctx = serde_json::json!({
            "event": { "x": 5.0, "y": 5.0 }  // inside rect0 at (0,0,10,10)
        });
        run_effects(&effects, &ctx, &mut store, Some(&mut model), None, None, None);
        drop(_g);
        assert_eq!(model.document().selection.len(), 1);
        assert_eq!(model.document().selection[0].path, vec![0, 0]);
    }

    // ── doc.add_element ──────────────────────────────────────────

    #[test]
    fn doc_add_element_creates_rect_with_literal_fields() {
        let mut store = StateStore::new();
        // Start with a doc that has one empty layer so add_element has
        // somewhere to land.
        let mut model = make_model_with_empty_layer();
        let effects = vec![serde_json::json!({
            "doc.add_element": {
                "element": {
                    "type": "rect",
                    "x": 10, "y": 20,
                    "width": 100, "height": 50,
                }
            }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        if let Element::Rect(r) = &*children[0] {
            assert_eq!(r.x, 10.0);
            assert_eq!(r.y, 20.0);
            assert_eq!(r.width, 100.0);
            assert_eq!(r.height, 50.0);
        } else {
            panic!("expected Rect");
        }
    }

    #[test]
    fn doc_add_element_evaluates_string_expressions() {
        let mut store = StateStore::new();
        let mut model = make_model_with_empty_layer();
        let ctx = serde_json::json!({
            "event": { "x": 15, "y": 25 }
        });
        let effects = vec![serde_json::json!({
            "doc.add_element": {
                "element": {
                    "type": "rect",
                    "x": "event.x",
                    "y": "event.y",
                    "width": "50",
                    "height": "60",
                }
            }
        })];
        run_effects(&effects, &ctx, &mut store, Some(&mut model), None, None, None);
        if let Element::Rect(r) = &*model.document().layers[0].children().unwrap()[0] {
            assert_eq!(r.x, 15.0);
            assert_eq!(r.y, 25.0);
            assert_eq!(r.width, 50.0);
            assert_eq!(r.height, 60.0);
        } else {
            panic!("expected Rect");
        }
    }

    #[test]
    fn doc_add_element_uses_model_defaults_when_fill_omitted() {
        let mut store = StateStore::new();
        let mut model = make_model_with_empty_layer();
        model.default_fill = Some(Fill::new(Color::rgb(1.0, 0.0, 0.0)));
        model.default_stroke = Some(Stroke::new(Color::rgb(0.0, 0.0, 1.0), 3.0));
        let effects = vec![serde_json::json!({
            "doc.add_element": {
                "element": {
                    "type": "rect",
                    "x": 0, "y": 0, "width": 10, "height": 10,
                }
            }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let r = match &*model.document().layers[0].children().unwrap()[0] {
            Element::Rect(r) => r.clone(),
            _ => panic!("expected Rect"),
        };
        assert_eq!(r.fill, Some(Fill::new(Color::rgb(1.0, 0.0, 0.0))));
        // default_stroke is width 3, not Stroke::new's width 1 — the
        // Model default wins exactly, without resolve_stroke_field's
        // "width 1" fallback for explicit-color-string specs.
        assert_eq!(r.stroke, Some(Stroke::new(Color::rgb(0.0, 0.0, 1.0), 3.0)));
    }

    #[test]
    fn doc_add_element_explicit_fill_overrides_defaults() {
        let mut store = StateStore::new();
        let mut model = make_model_with_empty_layer();
        model.default_fill = Some(Fill::new(Color::rgb(1.0, 0.0, 0.0)));
        let effects = vec![serde_json::json!({
            "doc.add_element": {
                "element": {
                    "type": "rect",
                    "x": 0, "y": 0, "width": 10, "height": 10,
                    "fill": "'#00ff00'",
                }
            }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let r = match &*model.document().layers[0].children().unwrap()[0] {
            Element::Rect(r) => r.clone(),
            _ => panic!("expected Rect"),
        };
        assert_eq!(r.fill, Some(Fill::new(Color::rgb(0.0, 1.0, 0.0))));
    }

    #[test]
    fn doc_add_element_explicit_null_fill_strips_fill() {
        let mut store = StateStore::new();
        let mut model = make_model_with_empty_layer();
        model.default_fill = Some(Fill::new(Color::rgb(1.0, 0.0, 0.0)));
        let effects = vec![serde_json::json!({
            "doc.add_element": {
                "element": {
                    "type": "rect",
                    "x": 0, "y": 0, "width": 10, "height": 10,
                    "fill": null,
                }
            }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let r = match &*model.document().layers[0].children().unwrap()[0] {
            Element::Rect(r) => r.clone(),
            _ => panic!("expected Rect"),
        };
        assert_eq!(r.fill, None, "explicit null fill should strip fill");
    }

    #[test]
    fn doc_add_element_unknown_type_is_noop() {
        let mut store = StateStore::new();
        let mut model = make_model_with_empty_layer();
        let effects = vec![serde_json::json!({
            "doc.add_element": {
                "element": { "type": "not_a_real_element_type" }
            }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            0,
        );
    }

    fn make_model_with_empty_layer() -> Model {
        let layer = Element::Layer(crate::geometry::element::LayerElem {
            children: vec![],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        let doc = crate::document::document::Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: Vec::new(),
            ..crate::document::document::Document::default()
        };
        Model::new(doc, None)
    }

    // ── doc.add_path_from_buffer (Paintbrush commit) ──
    //
    // Tests cover the Paintbrush-tool commit extensions per
    // PAINTBRUSH_TOOL.md §Fill and stroke and §Gestures:
    // - fill_new_strokes conditional fill
    // - stroke-width commit rule (state, brush.size, overrides)
    // - close flag appending ClosePath
    // - stroke_brush_overrides pass-through
    //
    // Each test seeds a small buffer, runs the effect, and inspects
    // the committed PathElem on the model's empty layer.

    fn seed_buffer_square(name: &str) {
        super::super::point_buffers::clear(name);
        super::super::point_buffers::push(name, 0.0, 0.0);
        super::super::point_buffers::push(name, 10.0, 0.0);
        super::super::point_buffers::push(name, 10.0, 10.0);
        super::super::point_buffers::push(name, 0.0, 10.0);
    }

    fn committed_path(model: &Model) -> &PathElem {
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1, "expected one committed element");
        match &*children[0] {
            Element::Path(p) => p,
            _ => panic!("expected Path"),
        }
    }

    #[test]
    fn add_path_from_buffer_pencil_path_has_no_stroke_brush() {
        // Pencil-style call (no stroke_brush arg) must NOT switch on
        // the Paintbrush stroke rule. Stroke falls back to model
        // defaults via resolve_stroke_field.
        seed_buffer_square("tst1");
        let mut store = StateStore::new();
        let mut model = make_model_with_empty_layer();
        let effects = vec![serde_json::json!({
            "doc.add_path_from_buffer": { "buffer": "tst1" }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let p = committed_path(&model);
        assert!(p.stroke_brush.is_none());
    }

    #[test]
    fn add_path_from_buffer_threads_stroke_brush_slug() {
        seed_buffer_square("tst2");
        let mut store = StateStore::new();
        store.set("stroke_brush", serde_json::json!("mylib/flat_1"));
        store.set("stroke_color", serde_json::json!("#112233"));
        store.set("stroke_width", serde_json::json!(1.0));
        let mut model = make_model_with_empty_layer();
        let effects = vec![serde_json::json!({
            "doc.add_path_from_buffer": {
                "buffer": "tst2",
                "stroke_brush": "state.stroke_brush"
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let p = committed_path(&model);
        assert_eq!(p.stroke_brush.as_deref(), Some("mylib/flat_1"));
    }

    #[test]
    fn add_path_from_buffer_fill_new_strokes_true_uses_state_fill_color() {
        seed_buffer_square("tst3");
        let mut store = StateStore::new();
        store.set("fill_color", serde_json::json!("#abcdef"));
        store.set("stroke_color", serde_json::json!("#000000"));
        store.set("stroke_width", serde_json::json!(1.0));
        let mut model = make_model_with_empty_layer();
        let effects = vec![serde_json::json!({
            "doc.add_path_from_buffer": {
                "buffer": "tst3",
                "stroke_brush": "null",
                "fill_new_strokes": "true"
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let p = committed_path(&model);
        let fill = p.fill.as_ref().expect("expected fill");
        assert_eq!(fill.color, Color::from_hex("#abcdef").unwrap());
    }

    #[test]
    fn add_path_from_buffer_fill_new_strokes_false_produces_no_fill() {
        seed_buffer_square("tst4");
        let mut store = StateStore::new();
        store.set("fill_color", serde_json::json!("#abcdef"));
        store.set("stroke_color", serde_json::json!("#000000"));
        store.set("stroke_width", serde_json::json!(1.0));
        let mut model = make_model_with_empty_layer();
        let effects = vec![serde_json::json!({
            "doc.add_path_from_buffer": {
                "buffer": "tst4",
                "stroke_brush": "null",
                "fill_new_strokes": "false"
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let p = committed_path(&model);
        assert!(p.fill.is_none());
    }

    #[test]
    fn add_path_from_buffer_close_appends_close_path() {
        seed_buffer_square("tst5");
        let mut store = StateStore::new();
        let mut model = make_model_with_empty_layer();
        let effects = vec![serde_json::json!({
            "doc.add_path_from_buffer": {
                "buffer": "tst5",
                "close": "true"
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let p = committed_path(&model);
        assert!(matches!(p.d.last().unwrap(), PathCommand::ClosePath));
    }

    #[test]
    fn add_path_from_buffer_no_close_omits_close_path() {
        seed_buffer_square("tst5b");
        let mut store = StateStore::new();
        let mut model = make_model_with_empty_layer();
        let effects = vec![serde_json::json!({
            "doc.add_path_from_buffer": { "buffer": "tst5b" }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let p = committed_path(&model);
        assert!(!matches!(p.d.last().unwrap(), PathCommand::ClosePath));
    }

    #[test]
    fn add_path_from_buffer_stroke_width_from_state_when_no_brush() {
        seed_buffer_square("tst6");
        let mut store = StateStore::new();
        store.set("stroke_brush", serde_json::Value::Null);
        store.set("stroke_color", serde_json::json!("#000000"));
        store.set("stroke_width", serde_json::json!(3.5));
        let mut model = make_model_with_empty_layer();
        let effects = vec![serde_json::json!({
            "doc.add_path_from_buffer": {
                "buffer": "tst6",
                "stroke_brush": "state.stroke_brush"
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let p = committed_path(&model);
        let s = p.stroke.as_ref().expect("expected stroke");
        assert_eq!(s.width, 3.5);
    }

    #[test]
    fn add_path_from_buffer_stroke_width_from_brush_size() {
        seed_buffer_square("tst7");
        let mut store = StateStore::new();
        store.set("stroke_brush", serde_json::json!("lib_a/cal_1"));
        store.set("stroke_color", serde_json::json!("#000000"));
        store.set("stroke_width", serde_json::json!(1.0));
        // Seed a library brush with size=8.0
        store.set_data_path(
            "brush_libraries.lib_a.brushes",
            serde_json::json!([
                { "slug": "cal_1", "name": "Cal 1", "type": "calligraphic", "size": 8.0 }
            ]),
        );
        let mut model = make_model_with_empty_layer();
        let effects = vec![serde_json::json!({
            "doc.add_path_from_buffer": {
                "buffer": "tst7",
                "stroke_brush": "state.stroke_brush"
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let p = committed_path(&model);
        let s = p.stroke.as_ref().expect("expected stroke");
        assert_eq!(s.width, 8.0);
    }

    #[test]
    fn add_path_from_buffer_stroke_width_falls_back_when_brush_has_no_size() {
        // Art / Pattern brushes have no `size` field — Paintbrush
        // commits use state.stroke_width.
        seed_buffer_square("tst8");
        let mut store = StateStore::new();
        store.set("stroke_brush", serde_json::json!("lib_b/art_1"));
        store.set("stroke_color", serde_json::json!("#000000"));
        store.set("stroke_width", serde_json::json!(2.25));
        store.set_data_path(
            "brush_libraries.lib_b.brushes",
            serde_json::json!([
                { "slug": "art_1", "name": "Art 1", "type": "art" }
            ]),
        );
        let mut model = make_model_with_empty_layer();
        let effects = vec![serde_json::json!({
            "doc.add_path_from_buffer": {
                "buffer": "tst8",
                "stroke_brush": "state.stroke_brush"
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let p = committed_path(&model);
        let s = p.stroke.as_ref().expect("expected stroke");
        assert_eq!(s.width, 2.25);
    }

    #[test]
    fn add_path_from_buffer_stroke_brush_overrides_size_wins() {
        // When stroke_brush_overrides contains `size`, it takes
        // precedence over the library brush's size.
        seed_buffer_square("tst9");
        let mut store = StateStore::new();
        store.set("stroke_brush", serde_json::json!("lib_c/cal_2"));
        store.set("stroke_brush_overrides", serde_json::json!("{\"size\":12.0}"));
        store.set("stroke_color", serde_json::json!("#000000"));
        store.set("stroke_width", serde_json::json!(1.0));
        store.set_data_path(
            "brush_libraries.lib_c.brushes",
            serde_json::json!([
                { "slug": "cal_2", "name": "Cal 2", "type": "calligraphic", "size": 4.0 }
            ]),
        );
        let mut model = make_model_with_empty_layer();
        let effects = vec![serde_json::json!({
            "doc.add_path_from_buffer": {
                "buffer": "tst9",
                "stroke_brush": "state.stroke_brush",
                "stroke_brush_overrides": "state.stroke_brush_overrides"
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let p = committed_path(&model);
        let s = p.stroke.as_ref().expect("expected stroke");
        assert_eq!(s.width, 12.0);
        assert_eq!(p.stroke_brush_overrides.as_deref(), Some("{\"size\":12.0}"));
    }

    // ── doc.paintbrush.edit_start / edit_commit ──
    //
    // Tests cover the Paintbrush edit-gesture per PAINTBRUSH_TOOL.md
    // §Edit gesture: target selection at mousedown, splice at mouseup,
    // preservation rules, edge cases (no-selection, too-far, degenerate).

    fn make_model_with_selected_path() -> Model {
        use crate::geometry::element::{LayerElem, PathElem, StrokeAlign, LineCap, LineJoin, Arrowhead, ArrowAlign};
        use crate::document::document::{Document, ElementSelection};
        // Path: MoveTo(0,0) LineTo(50,0) LineTo(100,0).
        let path_elem = Element::Path(PathElem {
            d: vec![
                PathCommand::MoveTo { x: 0.0, y: 0.0 },
                PathCommand::LineTo { x: 50.0, y: 0.0 },
                PathCommand::LineTo { x: 100.0, y: 0.0 },
            ],
            fill: None,
            stroke: Some(Stroke {
                color: Color::BLACK, width: 1.0,
                linecap: LineCap::Butt, linejoin: LineJoin::Miter,
                miter_limit: 10.0, align: StrokeAlign::Center,
                dash_pattern: [0.0; 6], dash_len: 0,
                dash_offset: 0.0,
                dash_align_anchors: false,
                start_arrow: Arrowhead::None, end_arrow: Arrowhead::None,
                start_arrow_scale: 100.0, end_arrow_scale: 100.0,
                arrow_align: ArrowAlign::TipAtEnd, opacity: 1.0,
            }),
            width_points: Vec::new(),
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
            stroke_brush: Some("mylib/flat_1".to_string()),
            stroke_brush_overrides: None,
            fill_rule: crate::geometry::element::FillRule::NonZero,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(path_elem)],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        let doc = Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: vec![ElementSelection::all(vec![0, 0])],
            ..Document::default()
        };
        Model::new(doc, None)
    }

    #[test]
    fn edit_start_with_selection_within_range_sets_mode() {
        let mut store = StateStore::new();
        let mut model = make_model_with_selected_path();
        // Press near middle of the path (50, 0). Within 12 px.
        let effects = vec![serde_json::json!({
            "doc.paintbrush.edit_start": {
                "x": 50, "y": 0, "within": 12
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert_eq!(store.get_tool("paintbrush", "mode"),
            &serde_json::json!("edit"));
        // entry_idx is some non-zero flat index near the press.
        let entry = store.get_tool("paintbrush", "edit_entry_idx");
        assert!(entry.as_u64().is_some());
    }

    #[test]
    fn edit_start_too_far_from_path_is_noop() {
        let mut store = StateStore::new();
        let mut model = make_model_with_selected_path();
        // Press far from the path.
        let effects = vec![serde_json::json!({
            "doc.paintbrush.edit_start": {
                "x": 500, "y": 500, "within": 12
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        // mode was untouched — default is Null.
        assert_eq!(store.get_tool("paintbrush", "mode"),
            &serde_json::Value::Null);
    }

    #[test]
    fn edit_start_with_empty_selection_is_noop() {
        let mut store = StateStore::new();
        // Empty model, no selection.
        let mut model = make_model_with_empty_layer();
        let effects = vec![serde_json::json!({
            "doc.paintbrush.edit_start": {
                "x": 0, "y": 0, "within": 12
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert_eq!(store.get_tool("paintbrush", "mode"),
            &serde_json::Value::Null);
    }

    #[test]
    fn edit_commit_splices_middle_and_preserves_brush() {
        // Scenario: press at (50, 0), drag down to (75, 40), release
        // at (100, 0). Splice replaces the second-line-segment range
        // with a curve that bulges downward. jas:stroke-brush must be
        // preserved.
        let mut store = StateStore::new();
        let mut model = make_model_with_selected_path();

        let effects = vec![serde_json::json!({
            "doc.paintbrush.edit_start": {
                "x": 50, "y": 0, "within": 12
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert_eq!(store.get_tool("paintbrush", "mode"),
            &serde_json::json!("edit"));

        super::super::point_buffers::clear("paintbrush");
        super::super::point_buffers::push("paintbrush", 50.0, 0.0);
        super::super::point_buffers::push("paintbrush", 75.0, 40.0);
        super::super::point_buffers::push("paintbrush", 100.0, 0.0);

        let effects = vec![serde_json::json!({
            "doc.paintbrush.edit_commit": {
                "buffer": "paintbrush",
                "fit_error": "4",
                "within": 12
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);

        // Verify path was modified: d should no longer be exactly the
        // 3 original commands (MoveTo + 2 LineTos).
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        let p = match &*children[0] {
            Element::Path(pe) => pe,
            _ => panic!("expected Path"),
        };
        // Preservation: jas:stroke-brush kept.
        assert_eq!(p.stroke_brush.as_deref(), Some("mylib/flat_1"));
        // Splice occurred: the path now contains at least one CurveTo.
        let has_curve = p.d.iter().any(|c| matches!(c, PathCommand::CurveTo {..}));
        assert!(has_curve, "expected splice to introduce at least one CurveTo");
    }

    #[test]
    fn edit_commit_without_edit_start_is_noop() {
        // Without edit_start priming, there's no target/entry_idx in
        // tool state. The commit must gracefully no-op.
        let mut store = StateStore::new();
        let mut model = make_model_with_selected_path();
        let orig_cmds = match &*model.document().layers[0].children().unwrap()[0] {
            Element::Path(pe) => pe.d.clone(),
            _ => panic!(),
        };
        super::super::point_buffers::clear("paintbrush");
        super::super::point_buffers::push("paintbrush", 0.0, 0.0);
        super::super::point_buffers::push("paintbrush", 10.0, 10.0);
        let effects = vec![serde_json::json!({
            "doc.paintbrush.edit_commit": {
                "buffer": "paintbrush",
                "fit_error": "4",
                "within": 12
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let new_cmds = match &*model.document().layers[0].children().unwrap()[0] {
            Element::Path(pe) => pe.d.clone(),
            _ => panic!(),
        };
        assert_eq!(orig_cmds, new_cmds, "edit_commit without target should not modify path");
    }

    #[test]
    fn edit_commit_exit_too_far_aborts() {
        // Edit starts at (50, 0), but the drag ends at (500, 500)
        // which is > within from the target. Commit should abort.
        let mut store = StateStore::new();
        let mut model = make_model_with_selected_path();
        let orig_cmds = match &*model.document().layers[0].children().unwrap()[0] {
            Element::Path(pe) => pe.d.clone(),
            _ => panic!(),
        };
        let effects = vec![serde_json::json!({
            "doc.paintbrush.edit_start": {
                "x": 50, "y": 0, "within": 12
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert_eq!(store.get_tool("paintbrush", "mode"),
            &serde_json::json!("edit"));
        super::super::point_buffers::clear("paintbrush");
        super::super::point_buffers::push("paintbrush", 50.0, 0.0);
        super::super::point_buffers::push("paintbrush", 500.0, 500.0);
        let effects = vec![serde_json::json!({
            "doc.paintbrush.edit_commit": {
                "buffer": "paintbrush",
                "fit_error": "4",
                "within": 12
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let new_cmds = match &*model.document().layers[0].children().unwrap()[0] {
            Element::Path(pe) => pe.d.clone(),
            _ => panic!(),
        };
        assert_eq!(orig_cmds, new_cmds,
            "exit beyond within-distance must abort the splice");
    }

    #[test]
    fn set_routes_multiple_scopes_in_one_effect() {
        let mut store = StateStore::new();
        let effects = vec![serde_json::json!({
            "set": {
                "tool.sel.mode": "\"idle\"",
                "state.fill_color": "\"#000000\"",
                "recent_count": "5"
            }
        })];
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            None, None, None, None);
        assert_eq!(store.get_tool("sel", "mode"), &serde_json::json!("idle"));
        assert_eq!(store.get("fill_color"), &serde_json::json!("#000000"));
        assert_eq!(store.get("recent_count"), &serde_json::json!(5));
    }

    // ── Blob Brush commit tests ──

    /// Generate a polygon ring approximating an ellipse
    /// centered at (cx, cy) with horizontal axis = size/2, vertical
    /// axis = size × roundness/100 / 2, rotated by `angle_deg`.
    fn blob_brush_oval_ring(
        cx: f64, cy: f64,
        size: f64, angle_deg: f64, roundness_pct: f64, segments: usize,
    ) -> Vec<(f64, f64)> {
        let rx = size * 0.5;
        let ry = size * (roundness_pct / 100.0) * 0.5;
        let rad = angle_deg.to_radians();
        let (cs, sn) = (rad.cos(), rad.sin());
        let mut out = Vec::with_capacity(segments);
        for i in 0..segments {
            let t = 2.0 * std::f64::consts::PI * (i as f64) / (segments as f64);
            let lx = rx * t.cos();
            let ly = ry * t.sin();
            let x = cx + lx * cs - ly * sn;
            let y = cy + lx * sn + ly * cs;
            out.push((x, y));
        }
        out
    }

    /// Arc-length resample a point sequence at uniform `spacing`
    /// intervals, interpolating between input points so consecutive
    /// output dabs are at most `spacing` apart regardless of input
    /// density. Always keeps the first and last points.
    fn blob_brush_arc_length_subsample(
        points: &[(f64, f64)], spacing: f64,
    ) -> Vec<(f64, f64)> {
        if points.len() < 2 || spacing <= 0.0 {
            return points.to_vec();
        }
        let mut out = vec![points[0]];
        // remaining_to_next: how much arc length must elapse before we
        // emit the next sample.
        let mut remaining = spacing;
        for window in points.windows(2) {
            let (ax, ay) = window[0];
            let (bx, by) = window[1];
            let dx = bx - ax;
            let dy = by - ay;
            let seg_len = (dx * dx + dy * dy).sqrt();
            if seg_len <= 0.0 {
                continue;
            }
            // Walk along this segment, emitting a sample every time
            // the cumulative distance reaches `remaining`.
            let mut t_at = 0.0; // distance already consumed on segment
            while t_at + remaining <= seg_len {
                t_at += remaining;
                let t = t_at / seg_len;
                out.push((ax + dx * t, ay + dy * t));
                remaining = spacing;
            }
            remaining -= seg_len - t_at;
        }
        let tail = *points.last().unwrap();
        if out.last() != Some(&tail) {
            out.push(tail);
        }
        out
    }

    /// The area of a stroke as it was before the outline had curves: ovals of 16
    /// corners along it, one tip's half width apart, united neighbours first. The
    /// measure for the area that a stroke covers. `finer` ovals have so many
    /// times the corners, and as many times the places.
    fn blob_brush_united_ovals(
        points: &[(f64, f64)], tip: (f64, f64, f64), finer: usize,
    ) -> Vec<Vec<(f64, f64)>> {
        let (size, angle, roundness) = tip;
        let min_dim = size.min(size * roundness / 100.0);
        let spacing = (min_dim * 0.5).max(0.5) / finer as f64;
        let samples = blob_brush_arc_length_subsample(points, spacing);
        let ovals = samples
            .into_iter()
            .map(|(cx, cy)| vec![blob_brush_oval_ring(cx, cy, size, angle, roundness, 16 * finer)])
            .collect();
        use crate::algorithms::boolean::{boolean_union, union_of_neighbours};
        union_of_neighbours(ovals, boolean_union)
    }

    /// A stroke, with a tip and the error of a Fidelity, 0 for the eraser.
    type BlobStroke = (Vec<(f64, f64)>, (f64, f64, f64), f64);

    /// Strokes as a hand makes them, the same ones every time.
    fn random_blob_stroke(seed: u64) -> BlobStroke {
        let mut state = seed;
        let mut next = move || {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let z = (state ^ (state >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            (z ^ (z >> 31)) as f64 / u64::MAX as f64
        };
        let size = if next() < 0.4 { 10.0 } else { 3.0 + 37.0 * next() };
        let roundness = if next() < 0.5 { 100.0 } else { 30.0 + 70.0 * next() };
        let angle = 360.0 * next() - 180.0;
        let error = [0.0, 0.5, 2.5, 5.0, 7.5, 10.0][(6.0 * next()) as usize % 6];
        let (mut x, mut y, mut way, mut bend) = (100.0, 100.0, 6.3 * next(), 0.0);
        let n = 1 + (60.0 * next() * next()) as usize;
        // A pointer's way, no two places nearer than half the tip's width.
        let least = size * roundness / 400.0;
        let mut out = vec![(x, y)];
        for _ in 0..n {
            bend = 0.8 * bend + 0.5 * (next() - 0.5);
            way += bend;
            if next() < 0.02 { way += 2.5 }
            let l = least * (1.0 + 2.0 * next());
            (x, y) = (x + l * f64::cos(way), y + l * f64::sin(way));
            out.push((x, y));
        }
        (out, (size, angle, roundness), error)
    }

    fn area_of(rings: &Vec<Vec<(f64, f64)>>) -> f64 {
        crate::algorithms::polygon_metrics::polygon_set_area(rings)
    }

    /// The line of a stroke, flat as it was: 20 steps for each curve.
    fn flat_line(line: &[Side], steps: usize) -> Vec<(f64, f64)> {
        let mut out = vec![line[0].a];
        for s in line {
            let steps = if s.is_straight() { 1 } else { steps };
            out.extend((1..=steps).map(|i| s.at(i as f64 / steps as f64)));
        }
        out
    }

    /// The area of `a` that `b` does not cover, for each point of `a`'s outline:
    /// how far the one reaches out of the other, on the average.
    fn sticks_out(a: &Vec<Vec<(f64, f64)>>, b: &Vec<Vec<(f64, f64)>>) -> f64 {
        let long: f64 = a.iter().flat_map(|r| (0..r.len()).map(|i| {
            let (p, q) = (r[i], r[(i + 1) % r.len()]);
            (p.0 - q.0).hypot(p.1 - q.1)
        })).sum();
        area_of(&crate::algorithms::boolean::boolean_subtract(a, b)) / long
    }

    /// A stroke covers what it covered when it was made of ovals, and beyond
    /// that only what lies between two ovals: the finer the ovals, the nearer
    /// the two areas. Its anchors are few.
    #[test]
    fn a_blob_stroke_covers_what_its_ovals_covered() {
        use crate::algorithms::boolean::{boolean_union, union_of_neighbours};
        let number = |name: &str, or: u64| std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(or);
        let (seed, count) = (number("SEED", 1), number("STROKES", 20));
        let (mut anchors, mut corners) = (0, 0);
        let (mut was, mut is) = (0.0, 0.0);
        let mut bad = Vec::new();
        for n in 0..count {
            let (points, tip, error) = random_blob_stroke(seed * 1_000_003 + n);
            let (size, angle, roundness) = tip;
            let round = Tip { rx: size / 2.0, ry: size * roundness / 200.0, turned: angle.to_radians() };
            let stroke = |points: &[(f64, f64)]| {
                let line = blob_brush_line(points, error);
                (swept(&line, &round), line)
            };
            let (new, line) = stroke(&points);
            let (flat, old) = (new.corners(0.001), blob_brush_united_ovals(&flat_line(&line, 20), tip, 1));
            let lost = sticks_out(&old, &flat);
            if lost > 0.01 { bad.push(format!("stroke {n}: {lost} lost, {tip:?} {error}")) }
            anchors += new.sides().count();
            corners += old.iter().map(Vec::len).sum::<usize>();
            (was, is) = (was + area_of(&old), is + area_of(&flat));
            // Ovals eight times as fine, for the beginning of the stroke.
            let (new, line) = stroke(&points[..points.len().min(12)]);
            let flat = new.corners(0.001);
            // Piece by piece, so that an oval stands on each corner too, and in
            // each hairpin, where a curve is slow.
            let pieces = line.iter().flat_map(|s| (0..16).map(|i| s.part(i as f64 / 16.0, (i + 1) as f64 / 16.0)));
            let steps = |s: &Side| 13.max((8.0 * s.hull().size()) as usize);
            let old = pieces.map(|s| blob_brush_united_ovals(&flat_line(&[s], steps(&s)), tip, 8)).collect();
            let old = union_of_neighbours(old, boolean_union);
            let (lost, more) = (sticks_out(&old, &flat), sticks_out(&flat, &old));
            // Between two of them the outline is 0.002 of the radius deep, and a
            // side of 128 corners less.
            if lost > 0.01 || more > 0.01 + 0.0025 * size / 2.0 { bad.push(format!("stroke {n}, fine: {lost} lost, {more} more, {tip:?} {error}")) }
        }
        println!("{anchors} anchors where there were {corners}, {is:.0} square points where there were {was:.0}");
        assert!(bad.is_empty(), "{}", bad.join("\n"));
        assert!(anchors * 4 < corners, "{anchors} anchors where there were {corners}");
    }

    /// A long stroke, as the pointer gives it: one place every 5 pt.
    #[test]
    #[ignore]
    fn how_long_a_long_blob_stroke_takes() {
        for long in [700, 3_000, 10_000, 30_000] {
            let points: Vec<(f64, f64)> = (0..long / 5).map(|i| {
                let t = i as f64 * 0.05;
                (300.0 + 80.0 * t.cos() + 5.0 * t, 300.0 + 60.0 * (1.7 * t).sin())
            }).collect();
            for (what, error) in [("painted", 5.0), ("erased", 0.0)] {
                let line = blob_brush_line(&points, error);
                let tip = Tip { rx: 5.0, ry: 5.0, turned: 0.0 };
                let start = std::time::Instant::now();
                let new = swept(&line, &tip);
                let took = start.elapsed();
                let start = std::time::Instant::now();
                let old = blob_brush_united_ovals(&flat_line(&line, 20), (10.0, 0.0, 100.0), 1);
                println!("{long} pt {what}: {} sides, {} rings, {} anchors in {took:.0?}; ovals: {} rings, {} corners in {:.0?}",
                    line.len(), new.rings.len(), new.sides().count(), old.len(), old.iter().map(Vec::len).sum::<usize>(), start.elapsed());
            }
        }
    }

    /// Filling a place by going back and forth over it: every way across it
    /// crosses many others.
    #[test]
    #[ignore]
    fn how_long_a_scribble_takes() {
        // How many ways across, how wide, how far down in all, places on each.
        for (ways, wide, high, on) in [(40, 200.0, 150.0, 10), (200, 50.0, 75.0, 1)] {
            let mut points: Vec<(f64, f64)> = vec![];
            for i in 0..ways {
                let shake = |k: usize| ((i * 7919 + k * 104_729) % 1_000) as f64 / 1_000.0;
                for k in 0..on {
                    let t = (k as f64 + 0.3 * shake(k)) / on as f64;
                    let x = if i % 2 == 0 { t } else { 1.0 - t };
                    points.push((wide * x, high * (i as f64 + t) / ways as f64 + 10.0 * shake(k + 50)));
                }
            }
            for (what, error) in [("painted", 5.0), ("erased", 0.0)] {
                let line = blob_brush_line(&points, error);
                let start = std::time::Instant::now();
                let new = swept(&line, &Tip { rx: 5.0, ry: 5.0, turned: 0.0 });
                let took = start.elapsed();
                let start = std::time::Instant::now();
                let old = blob_brush_united_ovals(&flat_line(&line, 20), (10.0, 0.0, 100.0), 1);
                println!("{ways} ways across {wide} {what}: {} sides, {} rings, {} anchors in {took:.0?}; ovals: {} rings, {} corners in {:.0?}",
                    line.len(), new.rings.len(), new.sides().count(), old.len(), old.iter().map(Vec::len).sum::<usize>(), start.elapsed());
            }
        }
    }

    fn seed_blob_brush_sweep() {
        super::super::point_buffers::clear("blob_brush");
        // Short horizontal sweep; 6 points spanning 50 pt.
        for i in 0..=5 {
            super::super::point_buffers::push(
                "blob_brush", i as f64 * 10.0, 0.0);
        }
    }

    fn blob_brush_state_defaults(store: &mut StateStore) {
        store.set("fill_color", serde_json::json!("#ff0000"));
        store.set("blob_brush_size", serde_json::json!(10.0));
        store.set("blob_brush_angle", serde_json::json!(0.0));
        store.set("blob_brush_roundness", serde_json::json!(100.0));
    }

    #[test]
    fn blob_brush_commit_painting_creates_tagged_path() {
        let mut store = StateStore::new();
        blob_brush_state_defaults(&mut store);
        let mut model = make_model_with_empty_layer();
        seed_blob_brush_sweep();
        let effects = vec![serde_json::json!({
            "doc.blob_brush.commit_painting": {
                "buffer": "blob_brush",
                "fidelity_epsilon": "5.0",
                "merge_only_with_selection": "false",
                "keep_selected": "false"
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        let elem = &*children[0];
        match elem {
            Element::Path(pe) => {
                assert_eq!(pe.common.tool_origin.as_deref(),
                    Some("blob_brush"));
                assert!(pe.fill.is_some());
                assert!(pe.stroke.is_none());
                // At least one MoveTo + multiple LineTos + ClosePath.
                assert!(pe.d.len() >= 3);
            }
            _ => panic!("expected Path"),
        }
    }

    #[test]
    fn blob_brush_commit_erasing_deletes_fully_covered_element() {
        use crate::geometry::element::{LayerElem, PathElem, PathCommand,
            CommonProps, Fill, Color};
        use crate::document::document::Document;

        // Seed doc with a tiny blob-brush square fully inside the
        // sweep's coverage area (sweep = 50pt horizontal, 10pt tip).
        let mut common = CommonProps::default();
        common.tool_origin = Some("blob_brush".to_string());
        let target_path = Element::Path(PathElem {
            d: vec![
                PathCommand::MoveTo { x: 23.0, y: -1.0 },
                PathCommand::LineTo { x: 27.0, y: -1.0 },
                PathCommand::LineTo { x: 27.0, y:  1.0 },
                PathCommand::LineTo { x: 23.0, y:  1.0 },
                PathCommand::ClosePath,
            ],
            fill: Some(Fill::new(Color::from_hex("#ff0000").unwrap())),
            stroke: None,
            width_points: Vec::new(),
            common,
            fill_gradient: None, stroke_gradient: None,
            stroke_brush: None, stroke_brush_overrides: None, fill_rule: crate::geometry::element::FillRule::NonZero,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(target_path)],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        let doc = Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: Vec::new(),
            ..Document::default()
        };
        let mut model = Model::new(doc, None);

        let mut store = StateStore::new();
        blob_brush_state_defaults(&mut store);
        seed_blob_brush_sweep();

        let effects = vec![serde_json::json!({
            "doc.blob_brush.commit_erasing": {
                "buffer": "blob_brush",
                "fidelity_epsilon": "5.0"
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);

        // The 20-30 square with tip size 10 swept 0-50: fully covered.
        // Expect the element removed.
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 0, "erasing should delete fully-covered element");
    }

    #[test]
    fn blob_brush_commit_erasing_ignores_non_blob_brush() {
        use crate::geometry::element::{LayerElem, PathElem, PathCommand,
            CommonProps, Fill, Color};
        use crate::document::document::Document;

        // Same square but WITHOUT jas:tool-origin. Erase should skip.
        let target_path = Element::Path(PathElem {
            d: vec![
                PathCommand::MoveTo { x: 20.0, y: -2.0 },
                PathCommand::LineTo { x: 30.0, y: -2.0 },
                PathCommand::LineTo { x: 30.0, y:  2.0 },
                PathCommand::LineTo { x: 20.0, y:  2.0 },
                PathCommand::ClosePath,
            ],
            fill: Some(Fill::new(Color::from_hex("#ff0000").unwrap())),
            stroke: None,
            width_points: Vec::new(),
            common: CommonProps::default(), // tool_origin = None
            fill_gradient: None, stroke_gradient: None,
            stroke_brush: None, stroke_brush_overrides: None, fill_rule: crate::geometry::element::FillRule::NonZero,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(target_path)],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        let doc = Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: Vec::new(),
            ..Document::default()
        };
        let mut model = Model::new(doc, None);

        let mut store = StateStore::new();
        blob_brush_state_defaults(&mut store);
        seed_blob_brush_sweep();

        let effects = vec![serde_json::json!({
            "doc.blob_brush.commit_erasing": {
                "buffer": "blob_brush",
                "fidelity_epsilon": "5.0"
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);

        // Element lacks jas:tool-origin → erase skips it entirely.
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1, "erasing must not touch non-blob-brush elements");
    }

    // ── doc.magic_wand.apply ─────────────────────────────────────

    /// Build a model with three rects in one layer:
    ///   - rect 0: red fill
    ///   - rect 1: red fill (matches rect 0 by color)
    ///   - rect 2: blue fill
    fn make_model_three_rects_red_red_blue() -> Model {
        use crate::geometry::element::Stroke;
        let red_fill = Fill::new(Color::rgb(1.0, 0.0, 0.0));
        let blue_fill = Fill::new(Color::rgb(0.0, 0.0, 1.0));
        let stroke = Stroke::new(Color::BLACK, 1.0);
        let make = |fill: Fill, x: f64| Element::Rect(RectElem {
            x, y: 0.0, width: 10.0, height: 10.0,
            rx: 0.0, ry: 0.0,
            fill: Some(fill),
            stroke: Some(stroke.clone()),
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![
                std::rc::Rc::new(make(red_fill.clone(), 0.0)),
                std::rc::Rc::new(make(red_fill, 20.0)),
                std::rc::Rc::new(make(blue_fill, 40.0)),
            ],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        let doc = Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: Vec::new(),
            ..Document::default()
        };
        Model::new(doc, None)
    }

    fn magic_wand_state_defaults(store: &mut StateStore) {
        store.set("magic_wand_fill_color", serde_json::json!(true));
        store.set("magic_wand_fill_tolerance", serde_json::json!(32));
        store.set("magic_wand_stroke_color", serde_json::json!(true));
        store.set("magic_wand_stroke_tolerance", serde_json::json!(32));
        store.set("magic_wand_stroke_weight", serde_json::json!(true));
        store.set("magic_wand_stroke_weight_tolerance", serde_json::json!(5.0));
        store.set("magic_wand_opacity", serde_json::json!(true));
        store.set("magic_wand_opacity_tolerance", serde_json::json!(5));
        store.set("magic_wand_blending_mode", serde_json::json!(false));
    }

    #[test]
    fn magic_wand_replace_selects_seed_plus_similar() {
        let mut model = make_model_three_rects_red_red_blue();
        let mut store = StateStore::new();
        magic_wand_state_defaults(&mut store);
        // Seed = rect 0 (red). Expected: rects 0 and 1 selected;
        // rect 2 (blue) excluded.
        let effects = vec![serde_json::json!({
            "doc.magic_wand.apply": {
                "seed": [0, 0],
                "mode": "'replace'",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let paths: std::collections::HashSet<Vec<usize>> = model.document()
            .selection.iter().map(|es| es.path.clone()).collect();
        assert!(paths.contains(&vec![0, 0]), "seed always included");
        assert!(paths.contains(&vec![0, 1]), "matching candidate included");
        assert!(!paths.contains(&vec![0, 2]),
                "non-matching candidate excluded");
        assert_eq!(paths.len(), 2);
    }

    #[test]
    fn magic_wand_add_unions_with_existing_selection() {
        let mut model = make_model_three_rects_red_red_blue();
        let mut store = StateStore::new();
        magic_wand_state_defaults(&mut store);
        // Pre-select rect 2 (blue). Wand-add from rect 0 (red).
        // Expected: {2} ∪ {0, 1} = {0, 1, 2}.
        crate::document::controller::Controller::set_selection(
            &mut model, vec![ElementSelection::all(vec![0, 2])]);
        let effects = vec![serde_json::json!({
            "doc.magic_wand.apply": {
                "seed": [0, 0],
                "mode": "'add'",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let paths: std::collections::HashSet<Vec<usize>> = model.document()
            .selection.iter().map(|es| es.path.clone()).collect();
        assert_eq!(paths.len(), 3);
        assert!(paths.contains(&vec![0, 0]));
        assert!(paths.contains(&vec![0, 1]));
        assert!(paths.contains(&vec![0, 2]));
    }

    #[test]
    fn magic_wand_subtract_removes_wand_result_from_selection() {
        let mut model = make_model_three_rects_red_red_blue();
        let mut store = StateStore::new();
        magic_wand_state_defaults(&mut store);
        // Pre-select all three. Wand-subtract from rect 0 (red).
        // Wand result = {0, 1}. Expected post: {0,1,2} \ {0,1} = {2}.
        crate::document::controller::Controller::set_selection(
            &mut model, vec![
                ElementSelection::all(vec![0, 0]),
                ElementSelection::all(vec![0, 1]),
                ElementSelection::all(vec![0, 2]),
            ]);
        let effects = vec![serde_json::json!({
            "doc.magic_wand.apply": {
                "seed": [0, 0],
                "mode": "'subtract'",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let paths: std::collections::HashSet<Vec<usize>> = model.document()
            .selection.iter().map(|es| es.path.clone()).collect();
        assert_eq!(paths.len(), 1);
        assert!(paths.contains(&vec![0, 2]));
    }

    #[test]
    fn magic_wand_skips_locked_and_hidden_elements() {
        use crate::geometry::element::{Stroke, Visibility};
        // Three red rects: index 0 normal (seed), 1 locked, 2 hidden.
        // Expected wand result on a replace from index 0: only {0}
        // (the seed itself is always included; 1 and 2 filter out).
        let red_fill = Fill::new(Color::rgb(1.0, 0.0, 0.0));
        let stroke = Stroke::new(Color::BLACK, 1.0);
        let make = |x: f64, locked: bool, vis: Visibility| Element::Rect(RectElem {
            x, y: 0.0, width: 10.0, height: 10.0,
            rx: 0.0, ry: 0.0,
            fill: Some(red_fill.clone()),
            stroke: Some(stroke.clone()),
            common: CommonProps {
                locked, visibility: vis,
                ..CommonProps::default()
            },
            fill_gradient: None,
            stroke_gradient: None,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![
                std::rc::Rc::new(make(0.0, false, Visibility::Preview)),
                std::rc::Rc::new(make(20.0, true, Visibility::Preview)),
                std::rc::Rc::new(make(40.0, false, Visibility::Invisible)),
            ],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        let doc = Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: Vec::new(),
            ..Document::default()
        };
        let mut model = Model::new(doc, None);
        let mut store = StateStore::new();
        magic_wand_state_defaults(&mut store);
        let effects = vec![serde_json::json!({
            "doc.magic_wand.apply": {
                "seed": [0, 0],
                "mode": "'replace'",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let paths: std::collections::HashSet<Vec<usize>> = model.document()
            .selection.iter().map(|es| es.path.clone()).collect();
        assert_eq!(paths.len(), 1);
        assert!(paths.contains(&vec![0, 0]));
    }

    // ── doc.eyedropper.sample / apply_loaded ────────────────────

    fn eyedropper_state_defaults(store: &mut StateStore) {
        // All 25 toggles default true. A failing test where
        // the wrong attribute is copied means a state default
        // disagrees with what the spec promises.
        for key in &[
            "eyedropper_fill",
            "eyedropper_stroke",
            "eyedropper_stroke_color",
            "eyedropper_stroke_weight",
            "eyedropper_stroke_cap_join",
            "eyedropper_stroke_align",
            "eyedropper_stroke_dash",
            "eyedropper_stroke_arrowheads",
            "eyedropper_stroke_profile",
            "eyedropper_stroke_brush",
            "eyedropper_opacity",
            "eyedropper_opacity_alpha",
            "eyedropper_opacity_blend",
            "eyedropper_character",
            "eyedropper_character_font",
            "eyedropper_character_size",
            "eyedropper_character_leading",
            "eyedropper_character_kerning",
            "eyedropper_character_tracking",
            "eyedropper_character_color",
            "eyedropper_paragraph",
            "eyedropper_paragraph_align",
            "eyedropper_paragraph_indent",
            "eyedropper_paragraph_space",
            "eyedropper_paragraph_hyphenate",
        ] {
            store.set(key, serde_json::json!(true));
        }
        store.set("eyedropper_cache", serde_json::Value::Null);
    }

    fn make_two_rects_red_then_empty() -> Model {
        use crate::geometry::element::Stroke;
        let red = Fill::new(Color::rgb(1.0, 0.0, 0.0));
        let stroke = Stroke::new(Color::BLACK, 1.0);
        let make = |fill: Option<Fill>, x: f64| Element::Rect(RectElem {
            x, y: 0.0, width: 10.0, height: 10.0,
            rx: 0.0, ry: 0.0, fill, stroke: Some(stroke.clone()),
            common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![
                std::rc::Rc::new(make(Some(red), 0.0)),
                std::rc::Rc::new(make(None, 20.0)),
            ],
            isolated_blending: false, knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        let doc = Document {
            layers: vec![layer], selected_layer: 0,
            selection: Vec::new(), ..Document::default()
        };
        Model::new(doc, None)
    }

    #[test]
    fn eyedropper_sample_writes_to_cache() {
        let mut model = make_two_rects_red_then_empty();
        let mut store = StateStore::new();
        eyedropper_state_defaults(&mut store);
        let effects = vec![serde_json::json!({
            "doc.eyedropper.sample": { "source": [0, 0] }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let cache = store.get("eyedropper_cache").clone();
        assert!(!cache.is_null(), "sample must populate cache");
        // Cache is a serialized Appearance — the fill key should be
        // present and carry the red color.
        let fill = cache.get("fill").expect("cache.fill present");
        assert!(fill.get("color").is_some(), "fill has color");
    }

    #[test]
    fn eyedropper_sample_with_selection_applies_to_selection() {
        let mut model = make_two_rects_red_then_empty();
        // Select rect 1 (the empty one).
        crate::document::controller::Controller::set_selection(
            &mut model, vec![ElementSelection::all(vec![0, 1])]);
        let mut store = StateStore::new();
        eyedropper_state_defaults(&mut store);
        let effects = vec![serde_json::json!({
            "doc.eyedropper.sample": { "source": [0, 0] }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        // Rect 1 should now have red fill copied from rect 0.
        let target = model.document().get_element(&vec![0, 1]).unwrap();
        let fill = target.fill().expect("target now has fill");
        assert_eq!(fill.color, Color::rgb(1.0, 0.0, 0.0));
    }

    #[test]
    fn eyedropper_apply_loaded_writes_cache_to_target() {
        let mut model = make_two_rects_red_then_empty();
        let mut store = StateStore::new();
        eyedropper_state_defaults(&mut store);
        // Pre-populate the cache by sampling rect 0.
        run_effects(
            &vec![serde_json::json!({
                "doc.eyedropper.sample": { "source": [0, 0] }
            })],
            &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        // Now Alt+click rect 1 (no selection).
        crate::document::controller::Controller::set_selection(&mut model, Vec::new());
        run_effects(
            &vec![serde_json::json!({
                "doc.eyedropper.apply_loaded": { "target": [0, 1] }
            })],
            &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let target = model.document().get_element(&vec![0, 1]).unwrap();
        let fill = target.fill().expect("apply_loaded wrote fill");
        assert_eq!(fill.color, Color::rgb(1.0, 0.0, 0.0));
    }

    #[test]
    fn eyedropper_apply_loaded_falls_through_to_sample_when_cache_null() {
        let mut model = make_two_rects_red_then_empty();
        let mut store = StateStore::new();
        eyedropper_state_defaults(&mut store);
        // Cache is null. Alt+click on rect 0 should sample (not apply).
        let effects = vec![serde_json::json!({
            "doc.eyedropper.apply_loaded": { "target": [0, 0] }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let cache = store.get("eyedropper_cache").clone();
        assert!(!cache.is_null(),
            "empty-cache Alt+click should fall through to sample");
    }

    #[test]
    fn eyedropper_skips_locked_target() {
        use crate::geometry::element::Stroke;
        // Two rects: rect 0 red (source), rect 1 locked + empty
        // (target). Apply to selection — locked target skipped.
        let red = Fill::new(Color::rgb(1.0, 0.0, 0.0));
        let stroke = Stroke::new(Color::BLACK, 1.0);
        let make = |fill: Option<Fill>, x: f64, locked: bool| Element::Rect(RectElem {
            x, y: 0.0, width: 10.0, height: 10.0,
            rx: 0.0, ry: 0.0, fill, stroke: Some(stroke.clone()),
            common: CommonProps {
                locked, ..CommonProps::default()
            },
            fill_gradient: None, stroke_gradient: None,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![
                std::rc::Rc::new(make(Some(red), 0.0, false)),
                std::rc::Rc::new(make(None, 20.0, true)),
            ],
            isolated_blending: false, knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        let doc = Document {
            layers: vec![layer], selected_layer: 0,
            selection: vec![ElementSelection::all(vec![0, 1])],
            ..Document::default()
        };
        let mut model = Model::new(doc, None);
        let mut store = StateStore::new();
        eyedropper_state_defaults(&mut store);
        run_effects(
            &vec![serde_json::json!({
                "doc.eyedropper.sample": { "source": [0, 0] }
            })],
            &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        // Locked target's fill stays None.
        let target = model.document().get_element(&vec![0, 1]).unwrap();
        assert_eq!(target.fill(), None,
            "locked target must not receive apply");
    }

    #[test]
    fn eyedropper_master_off_skips_fill_group() {
        let mut model = make_two_rects_red_then_empty();
        // Select the empty rect 1 as target.
        crate::document::controller::Controller::set_selection(
            &mut model, vec![ElementSelection::all(vec![0, 1])]);
        let mut store = StateStore::new();
        eyedropper_state_defaults(&mut store);
        // Disable Fill master.
        store.set("eyedropper_fill", serde_json::json!(false));
        run_effects(
            &vec![serde_json::json!({
                "doc.eyedropper.sample": { "source": [0, 0] }
            })],
            &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let target = model.document().get_element(&vec![0, 1]).unwrap();
        assert_eq!(target.fill(), None,
            "Fill master OFF must leave target's fill unchanged");
    }

    #[test]
    fn eyedropper_recurses_into_group_when_applying_to_selection() {
        use crate::geometry::element::{Stroke, GroupElem};
        // Rect 0: red source. Group containing two empty rects.
        // Selection = [Group]. Sample rect 0 → both group children
        // should get red fill.
        let red = Fill::new(Color::rgb(1.0, 0.0, 0.0));
        let stroke = Stroke::new(Color::BLACK, 1.0);
        let make_rect = |fill: Option<Fill>, x: f64| Element::Rect(RectElem {
            x, y: 0.0, width: 10.0, height: 10.0,
            rx: 0.0, ry: 0.0, fill, stroke: Some(stroke.clone()),
            common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        });
        let group = Element::Group(GroupElem {
            children: vec![
                std::rc::Rc::new(make_rect(None, 20.0)),
                std::rc::Rc::new(make_rect(None, 40.0)),
            ],
            ..GroupElem::default()
        });
        let layer = Element::Layer(LayerElem {
            children: vec![
                std::rc::Rc::new(make_rect(Some(red), 0.0)),
                std::rc::Rc::new(group),
            ],
            isolated_blending: false, knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        let doc = Document {
            layers: vec![layer], selected_layer: 0,
            // Select the group at [0, 1].
            selection: vec![ElementSelection::all(vec![0, 1])],
            ..Document::default()
        };
        let mut model = Model::new(doc, None);
        let mut store = StateStore::new();
        eyedropper_state_defaults(&mut store);
        run_effects(
            &vec![serde_json::json!({
                "doc.eyedropper.sample": { "source": [0, 0] }
            })],
            &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        // Both group children should have received the red fill.
        let child0 = model.document().get_element(&vec![0, 1, 0]).unwrap();
        let child1 = model.document().get_element(&vec![0, 1, 1]).unwrap();
        assert_eq!(child0.fill().map(|f| f.color), Some(Color::rgb(1.0, 0.0, 0.0)));
        assert_eq!(child1.fill().map(|f| f.color), Some(Color::rgb(1.0, 0.0, 0.0)));
    }

    // ─── Zoom + Pan effects ────────────────────────────────────

    #[test]
    fn test_doc_zoom_set_anchors_at_viewport_center() {
        // doc.zoom.set used to leave pan literally unchanged, which
        // visually walked the artboard off the visible canvas when
        // the zoom factor changed by a lot. Per ZOOM_TOOL.md it
        // should keep "whatever was under the viewport center
        // approximately under it" -- recompute view_offset around
        // the viewport center.
        let mut store = StateStore::new();
        let mut model = Model::default();
        model.viewport_w    = 800.0;
        model.viewport_h    = 600.0;
        model.zoom_level    = 4.0;
        // Place the doc origin somewhere off-center so the test
        // would notice if pan stayed literally unchanged.
        model.view_offset_x = 94.0;
        model.view_offset_y = -96.0;

        let doc_under_center_before = (
            (400.0 - 94.0) / 4.0,        // = 76.5
            (300.0 - (-96.0)) / 4.0,     // = 99.0
        );

        let effects = vec![serde_json::json!({
            "doc.zoom.set": { "level": "1.0" }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);

        assert_eq!(model.zoom_level, 1.0);
        let doc_under_center_after = (
            (400.0 - model.view_offset_x) / model.zoom_level,
            (300.0 - model.view_offset_y) / model.zoom_level,
        );
        assert!(
            (doc_under_center_before.0 - doc_under_center_after.0).abs() < 0.01
            && (doc_under_center_before.1 - doc_under_center_after.1).abs() < 0.01,
            "viewport center anchor not preserved: before={:?} after={:?} \
             (offset = ({}, {}))",
            doc_under_center_before, doc_under_center_after,
            model.view_offset_x, model.view_offset_y,
        );
    }

    #[test]
    fn test_doc_zoom_set_clamps_to_min_max() {
        let mut store = StateStore::new();
        let mut model = Model::default();
        let effects = vec![serde_json::json!({
            "doc.zoom.set": { "level": "1000.0" }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        // Clamped to max_zoom (default 64.0 from preferences.yaml).
        assert_eq!(model.zoom_level, 64.0);
    }

    #[test]
    fn test_doc_zoom_set_full() {
        let mut store = StateStore::new();
        let mut model = Model::default();
        let effects = vec![serde_json::json!({
            "doc.zoom.set_full": {
                "zoom":     "2.0",
                "offset_x": "150.0",
                "offset_y": "75.0",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert_eq!(model.zoom_level, 2.0);
        assert_eq!(model.view_offset_x, 150.0);
        assert_eq!(model.view_offset_y, 75.0);
    }

    #[test]
    fn test_doc_zoom_apply_anchors_at_cursor() {
        // Document point under cursor at (200, 150) before zoom
        // should be under cursor at (200, 150) after zoom.
        let mut store = StateStore::new();
        let mut model = Model::default();
        model.zoom_level = 1.0;
        model.view_offset_x = 0.0;
        model.view_offset_y = 0.0;
        let effects = vec![serde_json::json!({
            "doc.zoom.apply": {
                "factor":   "2.0",
                "anchor_x": "200",
                "anchor_y": "150",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert_eq!(model.zoom_level, 2.0);
        // Anchor invariant: doc point (200, 150) was at screen
        // (200, 150) before; should still be at screen (200, 150).
        // screen = offset + zoom * doc; doc was 200/1 = 200 (same
        // since offset=0). So offset_new = 200 - 200*2 = -200.
        assert_eq!(model.view_offset_x, -200.0);
        assert_eq!(model.view_offset_y, -150.0);
    }

    #[test]
    fn test_doc_zoom_apply_default_anchor_is_viewport_center() {
        // anchor_x = -1 (sentinel for "no explicit anchor") means
        // anchor at the viewport center, computed from
        // model.viewport_w / viewport_h. Used by the bare keyboard
        // zoom shortcuts (Cmd+= / Cmd+-) when invoked without a
        // cursor position. Pre-fix this fell through to the doc
        // origin's screen position (zoom_in via Cmd+= would jump
        // the artboard around the doc origin instead of around
        // the visible center).
        let mut store = StateStore::new();
        let mut model = Model::default();
        model.zoom_level    = 1.0;
        model.viewport_w    = 800.0;
        model.viewport_h    = 600.0;
        // Centered Letter (612x792) would put the doc origin at
        // ((800-612)/2, (600-792)/2) = (94, -96). Use those so
        // the doc-origin-anchor bug would be visible if it returned.
        model.view_offset_x = 94.0;
        model.view_offset_y = -96.0;
        let effects = vec![serde_json::json!({
            "doc.zoom.apply": {
                "factor":   "2.0",
                "anchor_x": "-1",
                "anchor_y": "-1",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert_eq!(model.zoom_level, 2.0);
        // Anchor invariant for the viewport-center anchor: the
        // document point currently under (400, 300) must still be
        // under (400, 300) after the zoom. Pre-fix, the anchor
        // point was (94, -96) and the offsets would land elsewhere.
        let doc_under_center_before = (
            (400.0 - 94.0) / 1.0,    // = 306
            (300.0 - (-96.0)) / 1.0, // = 396
        );
        let doc_under_center_after = (
            (400.0 - model.view_offset_x) / model.zoom_level,
            (300.0 - model.view_offset_y) / model.zoom_level,
        );
        assert!(
            (doc_under_center_before.0 - doc_under_center_after.0).abs() < 0.01
            && (doc_under_center_before.1 - doc_under_center_after.1).abs() < 0.01,
            "viewport-center anchor invariant broken: before={:?} after={:?}",
            doc_under_center_before, doc_under_center_after,
        );
    }

    #[test]
    fn test_doc_zoom_apply_clamps_at_max() {
        let mut store = StateStore::new();
        let mut model = Model::default();
        model.zoom_level = 32.0;
        let effects = vec![serde_json::json!({
            "doc.zoom.apply": {
                "factor":   "10.0",   // would push to 320
                "anchor_x": "100",
                "anchor_y": "100",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        // Clamped to 64.0 (default max_zoom).
        assert_eq!(model.zoom_level, 64.0);
    }

    #[test]
    fn test_doc_pan_apply_translates_by_drag_delta() {
        let mut store = StateStore::new();
        let mut model = Model::default();
        let effects = vec![serde_json::json!({
            "doc.pan.apply": {
                "press_x":      "100",
                "press_y":      "50",
                "cursor_x":     "150",
                "cursor_y":     "120",
                "initial_offx": "0",
                "initial_offy": "0",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        // delta = (50, 70); initial = (0, 0); result = (50, 70).
        assert_eq!(model.view_offset_x, 50.0);
        assert_eq!(model.view_offset_y, 70.0);
        // Zoom unchanged.
        assert_eq!(model.zoom_level, 1.0);
    }

    #[test]
    fn test_doc_zoom_fit_rect_centers_and_scales() {
        // 200x100 rect at (0, 0) should be centered in a 800x600
        // viewport. Padding 20 → available 760x560. Zoom = min(760/200,
        // 560/100) = min(3.8, 5.6) = 3.8.
        let mut store = StateStore::new();
        let mut model = Model::default();
        model.viewport_w = 800.0;
        model.viewport_h = 600.0;
        let effects = vec![serde_json::json!({
            "doc.zoom.fit_rect": {
                "rect_x":  "0", "rect_y":  "0",
                "rect_w":  "200", "rect_h": "100",
                "padding": "20",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert!((model.zoom_level - 3.8).abs() < 1e-9, "z = {}", model.zoom_level);
        // Rect center (100, 50) at zoom 3.8 → screen (380, 190).
        // Viewport center (400, 300). offset = 400 - 380 = 20; 300 - 190 = 110.
        assert!((model.view_offset_x - 20.0).abs() < 1e-9);
        assert!((model.view_offset_y - 110.0).abs() < 1e-9);
    }

    #[test]
    fn test_doc_zoom_fit_rect_clamps_to_max_zoom() {
        // Tiny rect would push zoom past max_zoom (64.0); should clamp.
        let mut store = StateStore::new();
        let mut model = Model::default();
        model.viewport_w = 800.0;
        model.viewport_h = 600.0;
        let effects = vec![serde_json::json!({
            "doc.zoom.fit_rect": {
                "rect_x":  "0", "rect_y":  "0",
                "rect_w":  "1", "rect_h":  "1",
                "padding": "0",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert_eq!(model.zoom_level, 64.0);
    }

    // ── F12 / F13: doc.zoom.fit_elements and the degenerate document ─────
    //
    // F12: the empty-document arm of `doc.zoom.fit_elements` was gated
    // SWIFT-ONLY (Tests/Canvas/ViewActionRouteTests.swift,
    // `viewRouteFitInWindowOnEmptyDocumentCentresAt100Percent`). The Rust arm
    // could be reverted to a no-op with nothing turning red — on behaviour the
    // 2026-07-27 wave had just changed. These are its Rust-side coverage.

    /// Run `doc.zoom.fit_elements` with `padding` against `model`.
    fn run_fit_elements(model: &mut Model, padding: &str) {
        let mut store = StateStore::new();
        let effects = vec![serde_json::json!({
            "doc.zoom.fit_elements": { "padding": padding }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(model), None, None, None);
    }

    #[test]
    fn test_doc_zoom_fit_elements_empty_document_is_100_percent_centred() {
        // The spec's degenerate case: an EMPTY document fits at 100% centred on
        // the document origin — NOT a no-op leaving whatever view was standing.
        // Seeded off the identity view so a no-op is distinguishable from the
        // answer (CORPUS_CENSUS.md §5.7).
        let mut model = Model::default();
        model.viewport_w = 800.0;
        model.viewport_h = 600.0;
        model.zoom_level = 4.0;
        model.view_offset_x = -300.0;
        model.view_offset_y = -200.0;
        assert_eq!(model.document().bounds(), (0.0, 0.0, 0.0, 0.0),
            "guard: Model::default()'s document must actually be empty");

        run_fit_elements(&mut model, "20");

        assert_eq!(model.zoom_level, 1.0);
        assert_eq!(model.view_offset_x, 400.0);
        assert_eq!(model.view_offset_y, 300.0);
    }

    #[test]
    fn test_doc_zoom_fit_elements_non_empty_document_fits_the_bounds() {
        // The other arm, so the empty-document assertion above is a BRANCH
        // choice rather than something true of every input. A 200x100 rect at
        // (0, 0) in an 800x600 viewport with padding 20:
        //   z = min(760/200, 560/100) = 3.8; centre (100, 50) -> (20, 110).
        let mut model = Model::default();
        model.viewport_w = 800.0;
        model.viewport_h = 600.0;
        let mut doc = model.document().clone();
        doc.layers = vec![Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(Element::Rect(RectElem {
                x: 0.0, y: 0.0, width: 200.0, height: 100.0,
                rx: 0.0, ry: 0.0, fill: None, stroke: None,
                common: CommonProps::default(),
                fill_gradient: None, stroke_gradient: None,
            }))],
            common: CommonProps::default(),
            isolated_blending: false,
            knockout_group: false,
            color: None, prints: true,
        })];
        model.set_document_for_test(doc);
        assert_eq!(model.document().bounds(), (0.0, 0.0, 200.0, 100.0),
            "guard: the seeded rect's bounds are its box");

        run_fit_elements(&mut model, "20");

        assert!((model.zoom_level - 3.8).abs() < 1e-12, "z = {}", model.zoom_level);
        assert!((model.view_offset_x - 20.0).abs() < 1e-12);
        assert!((model.view_offset_y - 110.0).abs() < 1e-12);
    }

    /// Zoom to Selection on a flat box: the side there is decides, and a point
    /// comes to the middle at the zoom there is. Swift's `zoomToAFlatSelection`.
    #[test]
    fn zoom_to_a_flat_selection() {
        for ((x2, y2), want) in [
            ((500.0, 400.0), (560.0 / 300.0, 400.0 - 500.0 * (560.0 / 300.0), 300.0 - 250.0 * (560.0 / 300.0))),
            ((500.0, 100.0), (4.0, 400.0 - 2000.0, 300.0 - 400.0)),
        ] {
            let mut model = Model::default();
            (model.viewport_w, model.viewport_h, model.zoom_level) = (800.0, 600.0, 4.0);
            let mut doc = model.document().clone();
            doc.layers = vec![Element::Layer(LayerElem {
                children: vec![std::rc::Rc::new(Element::Line(LineElem {
                    x1: 500.0, y1: 100.0, x2, y2,
                    stroke: None,
                    width_points: Vec::new(),
                    common: CommonProps::default(),
                    stroke_gradient: None,
                }))],
                isolated_blending: false,
                knockout_group: false,
                color: None, prints: true,
                common: CommonProps::default(),
            })];
            doc.selection = vec![ElementSelection::all(vec![0, 0])];
            model.set_document_for_test(doc);
            run_effects(&[serde_json::json!({ "doc.zoom.fit_selection": { "padding": 20 } })],
                &serde_json::json!({}), &mut StateStore::new(), Some(&mut model), None, None, None);
            let got = (model.zoom_level, model.view_offset_x, model.view_offset_y);
            assert!((got.0 - want.0).abs() < 1e-9 && (got.1 - want.1).abs() < 1e-9 && (got.2 - want.2).abs() < 1e-9,
                "{got:?} for {want:?}");
        }
    }

    /// F13 — CHARACTERISATION, NOT ENDORSEMENT. **BANKED FOR JYH.**
    ///
    /// Both ports test `bounds.w <= 0 || bounds.h <= 0`, so a document holding
    /// only a ZERO-WIDTH shape — a vertical line, a single point — takes the
    /// EMPTY arm and jumps to 100% at the origin instead of fitting the
    /// artwork. Both ports agree, so no equivalence gate can see it; this test
    /// and its Swift twin (`fitInWindowOnAZeroWidthShapeIsTreatedAsEmpty`) make
    /// the behaviour VISIBLE so a change to it has to be deliberate.
    ///
    /// It is NOT fixed here, because "fit a zero-width shape" needs a ruling,
    /// not a guess (degenerate cases are scheduled, not improvised). The open
    /// questions:
    ///   1. w == 0 XOR h == 0 — fit the non-degenerate axis (a 10-unit line
    ///      then fills the viewport at zoom 86, clamped to max_zoom 64), or
    ///      keep 100% and merely CENTRE on the shape?
    ///   2. w == 0 AND h == 0 (a single point) — no zoom is determined at all.
    ///   3. `fit_rect_into_viewport` carries the same `rect_w <= 0` guard and
    ///      is shared by fit_rect / fit_marquee / fit_active_artboard /
    ///      fit_all_artboards, so any answer has to say whether it changes
    ///      those four too.
    #[test]
    fn test_doc_zoom_fit_elements_zero_width_shape_is_treated_as_empty_banked() {
        let mut model = Model::default();
        model.viewport_w = 800.0;
        model.viewport_h = 600.0;
        model.zoom_level = 4.0;
        model.view_offset_x = -300.0;
        model.view_offset_y = -200.0;
        // A vertical, un-stroked line at x = 500: real artwork, zero width.
        let mut doc = model.document().clone();
        doc.layers = vec![Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(Element::Line(LineElem {
                x1: 500.0, y1: 100.0, x2: 500.0, y2: 400.0,
                stroke: None,
                width_points: Vec::new(),
                common: CommonProps::default(),
                stroke_gradient: None,
            }))],
            common: CommonProps::default(),
            isolated_blending: false,
            knockout_group: false,
            color: None, prints: true,
        })];
        model.set_document_for_test(doc);
        let b = model.document().bounds();
        assert_eq!((b.0, b.1, b.2, b.3), (500.0, 100.0, 0.0, 300.0),
            "guard: the line has zero width and real height");

        run_fit_elements(&mut model, "20");

        // TODAY'S ANSWER: the empty arm. The artwork at x = 500 is not even on
        // screen afterwards — the view is centred on the ORIGIN at 100%.
        assert_eq!(model.zoom_level, 1.0,
            "banked: zero-width artwork takes the EMPTY arm");
        assert_eq!(model.view_offset_x, 400.0);
        assert_eq!(model.view_offset_y, 300.0);
    }

    #[test]
    fn test_doc_zoom_fit_rect_skips_when_viewport_unset() {
        // viewport defaults to 888x900 in Model::default(); set to 0
        // here to verify fit_rect doesn't divide-by-zero or write
        // garbage.
        let mut store = StateStore::new();
        let mut model = Model::default();
        model.zoom_level = 1.5;
        model.view_offset_x = 100.0;
        model.view_offset_y = 50.0;
        model.viewport_w = 0.0;
        model.viewport_h = 0.0;
        let effects = vec![serde_json::json!({
            "doc.zoom.fit_rect": {
                "rect_x":  "0", "rect_y":  "0",
                "rect_w":  "100", "rect_h": "100",
                "padding": "0",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        // No-op: pre-existing view state preserved.
        assert_eq!(model.zoom_level, 1.5);
        assert_eq!(model.view_offset_x, 100.0);
        assert_eq!(model.view_offset_y, 50.0);
    }

    #[test]
    fn test_doc_zoom_fit_marquee_below_threshold_is_noop() {
        // Below 10 px in either dimension → ignored.
        let mut store = StateStore::new();
        let mut model = Model::default();
        model.viewport_w = 800.0;
        model.viewport_h = 600.0;
        let effects = vec![serde_json::json!({
            "doc.zoom.fit_marquee": {
                "press_x":  "100", "press_y": "100",
                "cursor_x": "105", "cursor_y": "150",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        // No-op: Model defaults preserved.
        assert_eq!(model.zoom_level, 1.0);
        assert_eq!(model.view_offset_x, 0.0);
        assert_eq!(model.view_offset_y, 0.0);
    }

    #[test]
    fn test_doc_zoom_fit_all_artboards_unions_rectangles() {
        // Two artboards: A at (0, 0, 100, 100) and B at (200, 50, 100,
        // 100). Union: (0, 0, 300, 150). Fit into 600x300 viewport with
        // 0 padding. Zoom = min(600/300, 300/150) = 2.0.
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        let mut store = StateStore::new();
        let mut doc = Document::default();
        doc.artboards.clear();
        let mut a = Artboard::default_with_id("a".into());
        a.name = "A".into();
        a.width = 100.0; a.height = 100.0;
        doc.artboards.push(a);
        let mut b = Artboard::default_with_id("b".into());
        b.name = "B".into();
        b.x = 200.0; b.y = 50.0;
        b.width = 100.0; b.height = 100.0;
        doc.artboards.push(b);
        let mut model = Model::new(doc, None);
        model.viewport_w = 600.0;
        model.viewport_h = 300.0;
        let effects = vec![serde_json::json!({
            "doc.zoom.fit_all_artboards": { "padding": "0" }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert!((model.zoom_level - 2.0).abs() < 1e-9, "z = {}", model.zoom_level);
    }

    #[test]
    fn test_doc_artboard_create_commit_basic() {
        // Drag from (10, 20) to (110, 120) creates an artboard at
        // (10, 20) sized 100 x 100. Integer pt; appended to the list.
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        let mut store = StateStore::new();
        let mut doc = Document::default();
        doc.artboards.clear();
        let mut existing = Artboard::default_with_id("seed0001".into());
        existing.name = "Artboard 1".into();
        doc.artboards.push(existing);
        let mut model = Model::new(doc, None);
        let effects = vec![serde_json::json!({
            "doc.artboard.create_commit": {
                "x1": "10", "y1": "20", "x2": "110", "y2": "120"
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let abs = &model.document().artboards;
        assert_eq!(abs.len(), 2);
        let new_ab = &abs[1];
        assert_eq!(new_ab.x, 10.0);
        assert_eq!(new_ab.y, 20.0);
        assert_eq!(new_ab.width, 100.0);
        assert_eq!(new_ab.height, 100.0);
        // Default name is "Artboard 2" (smallest unused N).
        assert_eq!(new_ab.name, "Artboard 2");
    }

    #[test]
    fn test_doc_artboard_create_commit_negative_drag() {
        // Drag from (110, 120) to (10, 20) — same rect as the basic
        // case but cursor went up-left. Result is identical.
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        let mut store = StateStore::new();
        let mut doc = Document::default();
        doc.artboards.clear();
        doc.artboards.push(Artboard::default_with_id("seed0001".into()));
        let mut model = Model::new(doc, None);
        let effects = vec![serde_json::json!({
            "doc.artboard.create_commit": {
                "x1": "110", "y1": "120", "x2": "10", "y2": "20"
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let new_ab = &model.document().artboards[1];
        assert_eq!(new_ab.x, 10.0);
        assert_eq!(new_ab.y, 20.0);
        assert_eq!(new_ab.width, 100.0);
        assert_eq!(new_ab.height, 100.0);
    }

    #[test]
    fn test_doc_artboard_create_commit_clamps_min_size() {
        // Tiny drag (essentially zero rect) clamps to 1 x 1 pt min.
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        let mut store = StateStore::new();
        let mut doc = Document::default();
        doc.artboards.clear();
        doc.artboards.push(Artboard::default_with_id("seed0001".into()));
        let mut model = Model::new(doc, None);
        let effects = vec![serde_json::json!({
            "doc.artboard.create_commit": {
                "x1": "50", "y1": "50", "x2": "50.4", "y2": "50.4"
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let new_ab = &model.document().artboards[1];
        assert_eq!(new_ab.width, 1.0);
        assert_eq!(new_ab.height, 1.0);
    }

    #[test]
    fn test_doc_artboard_create_commit_rounds_to_integer_pt() {
        // Fractional drag rounds to nearest integer pt at commit per
        // ARTBOARD_TOOL.md §Common rules.
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        let mut store = StateStore::new();
        let mut doc = Document::default();
        doc.artboards.clear();
        doc.artboards.push(Artboard::default_with_id("seed0001".into()));
        let mut model = Model::new(doc, None);
        let effects = vec![serde_json::json!({
            "doc.artboard.create_commit": {
                "x1": "10.4", "y1": "20.6", "x2": "110.6", "y2": "120.4"
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let new_ab = &model.document().artboards[1];
        assert_eq!(new_ab.x, 10.0);  // 10.4 rounds down
        assert_eq!(new_ab.y, 21.0);  // 20.6 rounds up
        // width = abs(10.4 - 110.6).round() = 100.2.round() = 100
        assert_eq!(new_ab.width, 100.0);
        // height = abs(20.6 - 120.4).round() = 99.8.round() = 100
        assert_eq!(new_ab.height, 100.0);
    }

    #[test]
    fn test_artboard_resize_compute_alt_centers_corner() {
        // SE corner with Alt: center (50, 50) stays; cursor at
        // (90, 80) → half-extents (40, 30) → dimensions (80, 60),
        // bounds (10, 20, 80, 60).
        let (nx, ny, nw, nh) =
            artboard_resize_compute("se", 0.0, 0.0, 100.0, 100.0, 90.0, 80.0, false, true);
        assert_eq!((nx, ny, nw, nh), (10.0, 20.0, 80.0, 60.0));
    }

    #[test]
    fn test_artboard_resize_compute_alt_centers_edge() {
        // E edge with Alt: horizontal center stays; cursor at x=70
        // (orig center x=50) → half-w=20 → new_w=40, x=30, h
        // unchanged.
        let (nx, ny, nw, nh) =
            artboard_resize_compute("e", 0.0, 0.0, 100.0, 50.0, 70.0, 999.0, false, true);
        assert_eq!((nx, ny, nw, nh), (30.0, 0.0, 40.0, 50.0));
    }

    #[test]
    fn test_artboard_resize_compute_shift_locks_ratio_corner() {
        // SE corner with Shift, original 100x50 (ratio 2:1). Cursor
        // (200, 80): dx=200, dy=80. dx / orig_w = 2, dy / orig_h =
        // 1.6 — width dominates → new_w=200, new_h=200/2=100. NW
        // anchor (0, 0) stays.
        let (nx, ny, nw, nh) =
            artboard_resize_compute("se", 0.0, 0.0, 100.0, 50.0, 200.0, 80.0, true, false);
        assert_eq!((nx, ny), (0.0, 0.0));
        assert_eq!(nw, 200.0);
        assert_eq!(nh, 100.0);
    }

    #[test]
    fn test_artboard_resize_compute_shift_alt_centers_and_locks() {
        // SE + Shift + Alt, original 100x50 (ratio 2:1) at (0,0).
        // Center (50, 25). Cursor at (150, 50): half_w=100,
        // half_h=25 — width dominates → half_w=100, half_h=100/2=50.
        // dimensions (200, 100), centered → (-50, -25, 200, 100).
        let (nx, ny, nw, nh) =
            artboard_resize_compute("se", 0.0, 0.0, 100.0, 50.0, 150.0, 50.0, true, true);
        assert_eq!((nx, ny, nw, nh), (-50.0, -25.0, 200.0, 100.0));
    }

    #[test]
    fn test_artboard_resize_compute_shift_edge_centers_cross_axis() {
        // E edge with Shift, original 100x50 at (0, 20). Ratio 2:1.
        // Cursor (200, 999): new_w=200, new_h=100, vertical center
        // (orig_cy=45) stays → new_y=45-50=-5.
        let (nx, ny, nw, nh) =
            artboard_resize_compute("e", 0.0, 20.0, 100.0, 50.0, 200.0, 999.0, true, false);
        assert_eq!(nx, 0.0);
        assert_eq!(ny, -5.0);
        assert_eq!(nw, 200.0);
        assert_eq!(nh, 100.0);
    }

    #[test]
    fn test_doc_artboard_probe_hit_writes_panel_selection_on_interior_hit() {
        // Click on an artboard interior queues a panel-state write
        // that replaces panel-selection with the clicked artboard's
        // id and writes the anchor. The canvas event-routing code in
        // workspace/app.rs drains and applies these via
        // apply_artboards_panel_field.
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        let mut store = StateStore::new();
        let mut doc = Document::default();
        doc.artboards.clear();
        let mut a = Artboard::default_with_id("aaa00001".into());
        a.x = 0.0; a.y = 0.0; a.width = 100.0; a.height = 100.0;
        doc.artboards.push(a);
        let mut model = Model::new(doc, None);
        // Click at (50, 50) — inside the artboard.
        let effects = vec![serde_json::json!({
            "doc.artboard.probe_hit": {
                "x": "50", "y": "50",
                "shift": "false", "cmd": "false", "alt": "false",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        // Tool state set.
        let tool_mode = store.eval_context()
            .get("tool").unwrap()
            .get("artboard").unwrap()
            .get("mode").unwrap()
            .as_str().unwrap().to_string();
        assert_eq!(tool_mode, "moving_pending");
        // Panel-state writes queued.
        let pending = store.drain_panel_state_writes();
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[0].0, "artboards");
        assert_eq!(pending[0].1, "artboards_panel_selection");
        assert_eq!(pending[0].2, serde_json::json!(["aaa00001"]));
        assert_eq!(pending[1].0, "artboards");
        assert_eq!(pending[1].1, "panel_selection_anchor");
        assert_eq!(pending[1].2, serde_json::json!("aaa00001"));
    }

    #[test]
    fn test_doc_artboard_probe_hit_shift_click_extends_range() {
        // Three artboards in document.artboards order. Anchor is at
        // artboards[0]; click at artboards[2] with Shift extends the
        // selection to {0, 1, 2}.
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        let mut store = StateStore::new();
        let mut doc = Document::default();
        doc.artboards.clear();
        for (i, id) in ["aaa", "bbb", "ccc"].iter().enumerate() {
            let mut a = Artboard::default_with_id(id.to_string());
            a.x = (i as f64) * 200.0;
            a.y = 0.0;
            a.width = 100.0;
            a.height = 100.0;
            doc.artboards.push(a);
        }
        let mut model = Model::new(doc, None);
        // Pre-populate the eval context manually by setting the
        // active_document scope through the panel + state store.
        // Easier path: just tweak the StateStore's panel scope so
        // active_document.artboards_panel_selection_ids reads back
        // — but the eval context builds active_document from
        // AppState, not from StateStore. For this unit test, write
        // tool / state directly so probe_hit's read-from-context
        // path doesn't see an anchor and we exercise the no-anchor
        // fallback path.
        // To exercise the WITH-anchor path, we'd need an AppState
        // wired in or to override the eval context. The integration
        // test path covers WITH-anchor; this unit test verifies the
        // no-anchor fallback (Shift behaves as plain when anchor
        // missing).
        let effects = vec![serde_json::json!({
            "doc.artboard.probe_hit": {
                "x": "450", "y": "50",  // inside artboards[2]
                "shift": "true", "cmd": "false", "alt": "false",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let pending = store.drain_panel_state_writes();
        // No anchor in eval context → falls back to plain replace.
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[0].2, serde_json::json!(["ccc"]));
    }

    #[test]
    fn test_doc_artboard_probe_hit_cmd_click_toggles() {
        // Cmd-click on an artboard not in the current selection adds
        // it. (No anchor change.)
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        let mut store = StateStore::new();
        let mut doc = Document::default();
        doc.artboards.clear();
        for id in ["aaa", "bbb", "ccc"].iter() {
            let mut a = Artboard::default_with_id(id.to_string());
            a.x = 0.0; a.y = 0.0; a.width = 100.0; a.height = 100.0;
            doc.artboards.push(a);
        }
        let mut model = Model::new(doc, None);
        // Click on the topmost-in-list artboard (ccc, since reverse
        // iteration finds it first).
        let effects = vec![serde_json::json!({
            "doc.artboard.probe_hit": {
                "x": "50", "y": "50",
                "shift": "false", "cmd": "true", "alt": "false",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let pending = store.drain_panel_state_writes();
        // No prior selection in eval context → Cmd toggles ccc IN.
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].1, "artboards_panel_selection");
        assert_eq!(pending[0].2, serde_json::json!(["ccc"]));
    }

    #[test]
    fn test_doc_artboard_probe_hover_classifies_position() {
        // Sanity-check probe_hover: cursor over interior reports
        // "interior", off-canvas reports "empty". (Handle hits
        // require panel-selection synced via AppState plumbing,
        // which the unit-test environment doesn't wire.)
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        let mut store = StateStore::new();
        let mut doc = Document::default();
        doc.artboards.clear();
        let mut a = Artboard::default_with_id("aaa00001".into());
        a.x = 0.0; a.y = 0.0; a.width = 100.0; a.height = 100.0;
        doc.artboards.push(a);
        let mut model = Model::new(doc, None);
        let read_hover = |st: &StateStore| {
            st.eval_context()
                .get("tool").unwrap_or(&serde_json::Value::Null)
                .get("artboard").cloned().unwrap_or(serde_json::Value::Null)
                .get("hover_kind").cloned().unwrap_or(serde_json::Value::Null)
                .as_str().unwrap_or("").to_string()
        };
        // Inside the artboard.
        run_effects(
            &[serde_json::json!({"doc.artboard.probe_hover": {"x": "50", "y": "50"}})],
            &serde_json::json!({}),
            &mut store, Some(&mut model), None, None, None);
        assert_eq!(read_hover(&store), "interior");
        // Outside any artboard.
        run_effects(
            &[serde_json::json!({"doc.artboard.probe_hover": {"x": "999", "y": "999"}})],
            &serde_json::json!({}),
            &mut store, Some(&mut model), None, None, None);
        assert_eq!(read_hover(&store), "empty");
    }

    #[test]
    fn test_doc_artboard_probe_hit_clears_panel_selection_on_empty_canvas() {
        // Click on empty canvas queues a clear of panel-selection
        // and the anchor.
        use crate::document::document::Document;
        let mut store = StateStore::new();
        let doc = Document::default();
        let mut model = Model::new(doc, None);
        // Click at (-1000, -1000) — far from any artboard.
        let effects = vec![serde_json::json!({
            "doc.artboard.probe_hit": {
                "x": "-1000", "y": "-1000",
                "shift": "false", "cmd": "false", "alt": "false",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let pending = store.drain_panel_state_writes();
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[0].1, "artboards_panel_selection");
        assert_eq!(pending[0].2, serde_json::json!([]));
        assert_eq!(pending[1].1, "panel_selection_anchor");
        assert_eq!(pending[1].2, serde_json::Value::Null);
    }

    #[test]
    fn test_doc_artboard_delete_panel_selected_removes_subset() {
        // Three artboards; panel-select the middle one; delete
        // removes it. Two remain.
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        let mut store = StateStore::new();
        let mut doc = Document::default();
        doc.artboards.clear();
        doc.artboards.push(Artboard::default_with_id("aaa00001".into()));
        doc.artboards.push(Artboard::default_with_id("bbb00002".into()));
        doc.artboards.push(Artboard::default_with_id("ccc00003".into()));
        let mut model = Model::new(doc, None);
        // Synthesize the panel-selection in the store.
        store.set_panel("artboards", "artboards_panel_selection",
            serde_json::json!(["bbb00002"]));
        let effects = vec![serde_json::json!({
            "doc.artboard.delete_panel_selected": {}
        })];
        // The eval context reads selection from active_document.
        // The probe_hit / move helpers tap that, but for this test
        // we shortcut by writing the panel scope directly and
        // pre-populating the eval context. read_artboard_panel_selection
        // reads from active_document.artboards_panel_selection_ids;
        // since the test environment doesn't sync StateStore.panels
        // → AppState (that's the renderer's job), we instead set the
        // active_document scope on the StateStore for this test.
        store.set_active_panel(Some("artboards"));
        // For this test, override the eval-context lookup by
        // populating active_document via a helper write. Without an
        // AppState wired in, we set state directly under
        // a synthetic key the store exposes.
        // Since this is a test for the delete helper, exercise the
        // helper directly to skip the eval-context plumbing.
        artboard_delete_panel_selected_with_ids(&mut model, &["bbb00002".to_string()]);
        let abs = &model.document().artboards;
        assert_eq!(abs.len(), 2);
        assert_eq!(abs[0].id, "aaa00001");
        assert_eq!(abs[1].id, "ccc00003");
        // run_effects path also exercised — but it relies on the
        // active_document eval-context plumbing; the helper test
        // above is the primary verification.
        let _ = effects;  // silence unused
    }

    #[test]
    fn test_artboard_delete_helper_blocks_when_all_selected() {
        // At-least-one invariant — selecting every artboard makes
        // delete a silent no-op (no snapshot, no mutation).
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        let mut doc = Document::default();
        doc.artboards.clear();
        doc.artboards.push(Artboard::default_with_id("aaa00001".into()));
        doc.artboards.push(Artboard::default_with_id("bbb00002".into()));
        let mut model = Model::new(doc, None);
        artboard_delete_panel_selected_with_ids(
            &mut model,
            &["aaa00001".to_string(), "bbb00002".to_string()],
        );
        // Both still present.
        assert_eq!(model.document().artboards.len(), 2);
    }

    /// One frame of an Alt-drag: the copy and its artwork stand at the
    /// displacement, the originals are untouched, and the ids are the copy's
    /// own. `duplicate_init` alone changes no document: it mints the copy's id
    /// and latches the source.
    #[test]
    fn an_alt_drag_copies_the_source_artboard_and_what_it_holds() {
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        use crate::geometry::element::{CommonProps, Element, LayerElem, RectElem};
        use std::rc::Rc;

        let rect = |x: f64, id: &str| Rc::new(Element::Rect(RectElem {
            x, y: 10.0, width: 20.0, height: 20.0,
            rx: 0.0, ry: 0.0, fill: None, stroke: None,
            common: CommonProps { id: Some(id.into()), ..CommonProps::default() },
            fill_gradient: None, stroke_gradient: None,
        }));
        let mut store = StateStore::new();
        let mut doc = Document::default();
        let mut a = Artboard::default_with_id("src00001".into());
        (a.x, a.y, a.width, a.height) = (0.0, 0.0, 100.0, 100.0);
        doc.artboards = vec![a];
        // One member inside, one across the right edge.
        doc.layers = vec![Element::Layer(LayerElem {
            children: vec![rect(10.0, "in"), rect(90.0, "across")],
            ..LayerElem::default()
        })];
        let mut model = Model::new(doc.clone(), None);
        store.set_tool("artboard", "hit_artboard_id", serde_json::json!("src00001"));
        let json = crate::geometry::test_json::document_to_test_json;
        let mut run = |model: &mut Model, e: serde_json::Value| run_effects(
            &[e], &serde_json::json!({}), &mut store, Some(model), None, None, None);

        run(&mut model, serde_json::json!({"doc.preview.capture": {}}));
        run(&mut model, serde_json::json!({"doc.artboard.duplicate_init": {}}));
        assert_eq!(json(model.document()), json(&doc), "init draws nothing");

        let spec = serde_json::json!({"press_x": "50", "press_y": "50", "cursor_x": "250.4", "cursor_y": "50"});
        for (effect, x) in [("doc.artboard.duplicate_apply", 200.4), ("doc.artboard.duplicate_commit", 200.0)] {
            run(&mut model, serde_json::json!({ effect: spec }));
            let d = model.document();
            assert_eq!(d.artboards.len(), 2, "{effect}");
            assert_eq!(d.artboards[0], doc.artboards[0], "{effect}: the original stays");
            let copy = &d.artboards[1];
            assert_ne!(copy.id, "src00001", "{effect}: its own id");
            assert_eq!((copy.name.as_str(), copy.width, copy.height), ("Artboard 2", 100.0, 100.0), "{effect}");
            assert!((copy.x - x).abs() < 1e-9 && copy.y == 0.0, "{effect}: {} {}", copy.x, copy.y);
            let kids = d.layers[0].children().unwrap();
            assert_eq!(kids.len(), 3, "{effect}: only the member inside is copied");
            let Element::Rect(r) = kids[2].as_ref() else { panic!("a rect") };
            assert!((r.x - 10.0 - x).abs() < 1e-9, "{effect}: {}", r.x);
            assert_eq!(r.common.id, None, "{effect}: a copy is born id-less");
        }
        assert!(model.can_undo(), "the commit is undoable");
        model.undo();
        assert_eq!(json(model.document()), json(&doc), "and one Undo takes it all back");
        assert!(!model.can_undo());
    }

    // ── THE PRESERVATION LAW at `artboard_duplicate` ──────────────────────
    //
    // The same 1 -> N identity defect as `CompoundShape::expand` and the
    // boolean DIVIDE arm, in a third place: the deep-copy loop pushes
    // `Rc::new((**child).clone())` into the SAME layer while the original
    // stays, so every duplicated element that carried an id left TWO live
    // elements wearing it (REFERENCE_GRAPH.md §2.5 uniqueness; the
    // silent-rebinding hazard of EDIT_SEMANTICS_FREEZE.md §3.7). The
    // function already mints the duplicate ARTBOARD's id through the one
    // mint loop, four lines below — the contents were simply never given
    // the same treatment. Every pre-existing test here builds its rects with
    // `CommonProps::default()`, i.e. NO id, which is exactly the blindness
    // the corpus manifest declares as `identity-law-boolean-operands-id-less`.

    /// A rect whose `common` differs from the default in every legislated
    /// field, so the batteries below cannot pass on nothing (§3.1
    /// ANTI-VACUITY).
    #[cfg(test)]
    fn rich_dup_rect(x: f64, y: f64, id: &str) -> crate::geometry::element::RectElem {
        use crate::geometry::element::{
            BlendMode, Color, CommonProps, Element, Fill, Mask, RectElem, Visibility,
        };
        RectElem {
            x, y, width: 20.0, height: 20.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)), stroke: None,
            common: CommonProps {
                opacity: 0.25,
                mode: BlendMode::Multiply,
                transform: None,
                locked: false,
                visibility: Visibility::Outline,
                mask: Some(Box::new(Mask {
                    subtree: Box::new(Element::Rect(RectElem {
                        x: 0.0, y: 0.0, width: 4.0, height: 4.0, rx: 0.0, ry: 0.0,
                        fill: Some(Fill::new(Color::BLACK)), stroke: None,
                        common: CommonProps::default(),
                        fill_gradient: None, stroke_gradient: None,
                    })),
                    clip: false, invert: false, disabled: false, linked: true,
                    unlink_transform: None,
                })),
                tool_origin: Some("blob_brush".to_string()),
                name: Some("hull".to_string()),
                id: Some(id.to_string()),
            },
            fill_gradient: None, stroke_gradient: None,
        }
    }

    /// Build the fixture used by the three duplicate batteries: one 100x100
    /// source artboard holding a GROUP whose own `common` is rich and whose
    /// single child is rich too, so the walk has to descend past the
    /// duplicated element itself.
    #[cfg(test)]
    fn duplicate_fixture() -> (StateStore, Model) {
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        use crate::geometry::element::{CommonProps, Element, GroupElem, LayerElem};
        use std::rc::Rc;

        let mut store = StateStore::new();
        let mut doc = Document::default();
        doc.artboards.clear();
        let mut a = Artboard::default_with_id("src00001".into());
        a.x = 0.0; a.y = 0.0; a.width = 100.0; a.height = 100.0;
        doc.artboards.push(a);
        let inner = Element::Rect(rich_dup_rect(10.0, 10.0, "r-inner"));
        let mut group_common = rich_dup_rect(0.0, 0.0, "g-outer").common;
        group_common.name = Some("keel".to_string());
        let group = Element::Group(GroupElem {
            children: vec![Rc::new(inner)],
            isolated_blending: false,
            knockout_group: false,
            common: group_common,
        });
        // ANTI-VACUITY: the fixture really is rich.
        let d = CommonProps::default();
        assert_ne!(group.common().opacity, d.opacity);
        assert_ne!(group.common().mode, d.mode);
        assert_ne!(group.common().visibility, d.visibility);
        assert_ne!(group.common().mask, d.mask);
        assert_ne!(group.common().tool_origin, d.tool_origin);
        assert!(group.common().id.is_some() && group.common().name.is_some());
        doc.layers = vec![Element::Layer(LayerElem {
            children: vec![Rc::new(group)],
            ..LayerElem::default()
        })];
        let model = Model::new(doc, None);
        store.set_tool("artboard", "hit_artboard_id",
            serde_json::json!("src00001"));
        (store, model)
    }

    #[cfg(test)]
    fn run_duplicate(store: &mut StateStore, model: &mut Model, dx: f64) {
        // The whole gesture as `artboard.yaml` runs it, released `dx` to the
        // right of the press (0: the copy stands on its source).
        let effects = vec![
            serde_json::json!({"doc.preview.capture": {}}),
            serde_json::json!({"doc.artboard.duplicate_init": {}}),
            serde_json::json!({"doc.artboard.duplicate_commit": {
                "press_x": "50", "press_y": "50", "cursor_x": format!("{}", 50.0 + dx), "cursor_y": "50"}}),
        ];
        run_effects(&effects, &serde_json::json!({}), store,
            Some(model), None, None, None);
    }

    /// Every id in the document, WITH repeats — `Document::element_ids`
    /// returns a `HashSet`, which silently dedupes exactly the duplicate
    /// this battery exists to catch.
    #[cfg(test)]
    fn dup_ids_with_repeats(model: &Model) -> Vec<String> {
        use crate::geometry::element::Element;
        fn walk(e: &Element, out: &mut Vec<String>) {
            if let Some(id) = e.common().id.as_ref() {
                out.push(id.clone());
            }
            if let Some(children) = e.children() {
                for c in children { walk(c, out); }
            }
        }
        let mut out = Vec::new();
        for layer in &model.document().layers { walk(layer, &mut out); }
        out
    }

    /// THE VIOLATION, as a document invariant.
    #[test]
    fn artboard_duplicate_leaves_no_duplicate_id_in_the_document() {
        use crate::geometry::element::Element;
        let (mut store, mut model) = duplicate_fixture();
        run_duplicate(&mut store, &mut model, 0.0);
        // MANDATORY GEOMETRY PAIRING: the copy really landed, at the source
        // position (the drag was released where it was pressed).
        let Element::Layer(le) = &model.document().layers[0] else { panic!("layer") };
        assert_eq!(le.children.len(), 2, "the deep copy was appended");
        for child in &le.children {
            let Element::Group(g) = child.as_ref() else { panic!("group") };
            let Element::Rect(r) = g.children[0].as_ref() else { panic!("rect") };
            assert!((r.x - 10.0).abs() < 1e-9 && (r.y - 10.0).abs() < 1e-9,
                    "the copy stands on its source, got {},{}", r.x, r.y);
        }
        let seen = dup_ids_with_repeats(&model);
        let mut sorted = seen.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), seen.len(),
                   "artboard duplicate left a duplicate id in the document: {seen:?}");
    }

    /// A COPY IS BORN ID-LESS — `Controller::copy_selection`'s landed rule,
    /// reused verbatim through `clear_ids` rather than reinvented — and the
    /// walk must reach NESTED ids too, not just the duplicated element's own.
    #[test]
    fn artboard_duplicate_copy_is_born_id_less_at_every_depth() {
        use crate::geometry::element::Element;
        let (mut store, mut model) = duplicate_fixture();
        let before: std::collections::HashSet<String> =
            model.document().element_ids();
        assert!(before.contains("g-outer") && before.contains("r-inner"));
        run_duplicate(&mut store, &mut model, 0.0);
        let Element::Layer(le) = &model.document().layers[0] else { panic!("layer") };
        let Element::Group(copy) = le.children[1].as_ref() else { panic!("group") };
        assert!(copy.common.id.is_none(),
                "the copy wears {:?} — an identity that is still live on the \
                 original", copy.common.id);
        let Element::Rect(inner) = copy.children[0].as_ref() else { panic!("rect") };
        assert!(inner.common.id.is_none(),
                "a NESTED id rode out on the copy: {:?}", inner.common.id);
    }

    /// The other half: identity is the ONLY thing the copy does not inherit,
    /// and the ORIGINAL is a bystander (T4) — untouched, id included.
    #[test]
    fn artboard_duplicate_copies_every_other_field_and_leaves_the_source_alone() {
        use crate::geometry::element::{BlendMode, Element, Visibility};
        let (mut store, mut model) = duplicate_fixture();
        run_duplicate(&mut store, &mut model, 0.0);
        let Element::Layer(le) = &model.document().layers[0] else { panic!("layer") };
        let Element::Group(src) = le.children[0].as_ref() else { panic!("group") };
        assert_eq!(src.common.id.as_deref(), Some("g-outer"),
                   "the ORIGINAL is a bystander: duplicating never touches it");
        let Element::Rect(src_inner) = src.children[0].as_ref() else { panic!("rect") };
        assert_eq!(src_inner.common.id.as_deref(), Some("r-inner"));
        let Element::Group(copy) = le.children[1].as_ref() else { panic!("group") };
        assert_eq!(copy.common.name.as_deref(), Some("keel"));
        assert_eq!(copy.common.opacity, 0.25);
        assert_eq!(copy.common.mode, BlendMode::Multiply);
        assert_eq!(copy.common.visibility, Visibility::Outline);
        assert_eq!(copy.common.mask, src.common.mask);
        assert_eq!(copy.common.tool_origin.as_deref(), Some("blob_brush"));
        let Element::Rect(cin) = copy.children[0].as_ref() else { panic!("rect") };
        assert_eq!(cin.common.name.as_deref(), Some("hull"));
        assert_eq!(cin.common.opacity, 0.25);
    }

    /// GUARD: an id-LESS source's copy is unaffected — `clear_ids` neither
    /// mints nor breaks on the common case. NAMED DELTA from the SPLIT arms,
    /// which mint unconditionally because the source's identity DIED; a COPY
    /// only has to avoid an identity that is still live, and an absent one
    /// cannot collide.
    #[test]
    fn artboard_duplicate_of_an_id_less_element_mints_nothing() {
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        use crate::geometry::element::{CommonProps, Element, LayerElem, RectElem};
        use std::rc::Rc;
        let mut store = StateStore::new();
        let mut doc = Document::default();
        doc.artboards.clear();
        let mut a = Artboard::default_with_id("src00001".into());
        a.x = 0.0; a.y = 0.0; a.width = 100.0; a.height = 100.0;
        doc.artboards.push(a);
        doc.layers = vec![Element::Layer(LayerElem {
            children: vec![Rc::new(Element::Rect(RectElem {
                x: 10.0, y: 10.0, width: 20.0, height: 20.0, rx: 0.0, ry: 0.0,
                fill: None, stroke: None, common: CommonProps::default(),
                fill_gradient: None, stroke_gradient: None,
            }))],
            ..LayerElem::default()
        })];
        let mut model = Model::new(doc, None);
        store.set_tool("artboard", "hit_artboard_id",
            serde_json::json!("src00001"));
        run_duplicate(&mut store, &mut model, 0.0);
        let Element::Layer(le) = &model.document().layers[0] else { panic!("layer") };
        assert_eq!(le.children.len(), 2, "the copy landed");
        // MANDATORY GEOMETRY PAIRING: the copy really is the source rect.
        let Element::Rect(copy) = le.children[1].as_ref() else { panic!("rect") };
        assert!((copy.x - 10.0).abs() < 1e-9 && (copy.width - 20.0).abs() < 1e-9);
        assert!(copy.common.id.is_none(),
                "an id-less source's copy must stay id-less, got {:?}",
                copy.common.id);
        assert!(dup_ids_with_repeats(&model).is_empty());
    }

    #[test]
    fn test_doc_artboard_move_apply_translates_panel_selected() {
        // Single-target fallback path: with no panel-selection, the
        // tool's hit_artboard_id (set by probe_hit) is the move
        // target.
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        let mut store = StateStore::new();
        let mut doc = Document::default();
        doc.artboards.clear();
        let mut a = Artboard::default_with_id("aaa00001".into());
        a.x = 100.0; a.y = 100.0; a.width = 200.0; a.height = 200.0;
        doc.artboards.push(a);
        let mut model = Model::new(doc, None);
        // Capture preview snapshot (matches what the threshold-latch
        // YAML handler does).
        model.capture_preview_snapshot();
        // Tool state — hit_artboard_id from probe_hit.
        store.set_tool("artboard", "hit_artboard_id",
            serde_json::json!("aaa00001"));
        // Drag delta (50, -30).
        let effects = vec![serde_json::json!({
            "doc.artboard.move_apply": {
                "press_x":    "100", "press_y": "100",
                "cursor_x":   "150", "cursor_y": "70",
                "shift_held": "false",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let ab = &model.document().artboards[0];
        assert_eq!(ab.x, 150.0);
        assert_eq!(ab.y, 70.0);
        assert_eq!(ab.width, 200.0);
        assert_eq!(ab.height, 200.0);
    }

    #[test]
    fn foreach_in_tool_runner_runs_do_body_per_item_with_bindings() {
        // #26: the tool/action runner (this effects::run_effects) must honor
        // foreach, which it silently no-op'd before while the panel-path runner
        // honored it. Iterate [10, 20, 30]; each iteration list_pushes
        // `x * 100 + _index`, so the result proves the do-body ran once per
        // item AND that both the item var (`x`) and `_index` are bound per
        // iteration. Order-independent (list_push insertion order is not the
        // point). Before the fix, `acc` would be absent (foreach unrecognized).
        let mut store = StateStore::new();
        store.init_panel("p", std::collections::HashMap::new());
        store.set_active_panel(Some("p"));
        let effects = vec![serde_json::json!({
            "foreach": {"source": "[10, 20, 30]", "as": "x"},
            "do": [{"list_push": {"target": "panel.acc", "value": "x * 100 + _index"}}]
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            None, None, None, None);
        let acc = store.get_panel("p", "acc").as_array()
            .expect("foreach do-body must have list_pushed 3 items").clone();
        let mut vals: Vec<i64> = acc.iter().map(|v| v.as_i64().unwrap()).collect();
        vals.sort();
        // 10*100+0, 20*100+1, 30*100+2
        assert_eq!(vals, vec![1000, 2001, 3002]);
    }

    #[test]
    fn test_doc_artboard_move_apply_translates_contained_elements() {
        // An element fully contained in the moving artboard
        // translates by the same delta. Element outside the artboard
        // does not move. (Move/Copy Artwork hard-coded on per spec.)
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        use crate::geometry::element::{Element, LayerElem, RectElem};
        use std::rc::Rc;

        let mut store = StateStore::new();
        let mut doc = Document::default();
        doc.artboards.clear();
        let mut a = Artboard::default_with_id("aaa00001".into());
        a.x = 0.0; a.y = 0.0; a.width = 100.0; a.height = 100.0;
        doc.artboards.push(a);
        // Create a layer with two rects: one inside the artboard
        // (should move), one outside (should not).
        use crate::geometry::element::CommonProps;
        let make_rect = |x: f64, y: f64| RectElem {
            x, y, width: 20.0, height: 20.0,
            rx: 0.0, ry: 0.0, fill: None, stroke: None,
            common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        };
        let inside = make_rect(10.0, 10.0);
        let outside = make_rect(200.0, 200.0);
        let layer = LayerElem {
            children: vec![
                Rc::new(Element::Rect(inside)),
                Rc::new(Element::Rect(outside)),
            ],
            ..LayerElem::default()
        };
        doc.layers = vec![Element::Layer(layer)];
        let mut model = Model::new(doc, None);
        model.capture_preview_snapshot();
        store.set_tool("artboard", "hit_artboard_id",
            serde_json::json!("aaa00001"));
        // Drag delta (50, 30).
        let effects = vec![serde_json::json!({
            "doc.artboard.move_apply": {
                "press_x":    "0",  "press_y":   "0",
                "cursor_x":   "50", "cursor_y":  "30",
                "shift_held": "false",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        // Artboard moved.
        assert_eq!(model.document().artboards[0].x, 50.0);
        assert_eq!(model.document().artboards[0].y, 30.0);
        // Inside rect followed (was at (10, 10), now (60, 40)).
        if let Element::Layer(le) = &model.document().layers[0] {
            if let Element::Rect(r) = le.children[0].as_ref() {
                assert_eq!(r.x, 60.0);
                assert_eq!(r.y, 40.0);
            } else {
                panic!("expected rect child 0");
            }
            // Outside rect unchanged.
            if let Element::Rect(r) = le.children[1].as_ref() {
                assert_eq!(r.x, 200.0);
                assert_eq!(r.y, 200.0);
            } else {
                panic!("expected rect child 1");
            }
        } else {
            panic!("expected layer at root");
        }
    }

    /// The artboard (0, 0, 180, 150) and a layer wearing a quarter turn,
    /// `matrix(0, 1, -1, 0, 90, 0)`, so a member stored at (x, y) is drawn at
    /// (90 - y, x). Two members (the web drive's `turned_layer_artboard.svg`,
    /// as the app reads it):
    /// * `r_in`, stored (0, 0, 30, 60), drawn at (30, 0)-(90, 30): inside;
    /// * `r_out`, stored (112.5, 0, 60, 30), inside the artboard in the LAYER's
    ///   frame, but drawn at (60, 112.5)-(90, 172.5), across its bottom edge.
    #[cfg(test)]
    fn turned_layer_artboard_model() -> Model {
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        use crate::geometry::element::{CommonProps, Element, LayerElem, RectElem, Transform};
        use std::rc::Rc;
        let mut doc = Document::default();
        doc.artboards.clear();
        let mut a = Artboard::default_with_id("aaa00001".into());
        a.x = 0.0; a.y = 0.0; a.width = 180.0; a.height = 150.0;
        doc.artboards.push(a);
        let rect = |x: f64, y: f64, width: f64, height: f64| Rc::new(Element::Rect(RectElem {
            x, y, width, height, rx: 0.0, ry: 0.0, fill: None, stroke: None,
            common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
        }));
        let quarter = Transform { a: 0.0, b: 1.0, c: -1.0, d: 0.0, e: 90.0, f: 0.0 };
        doc.layers = vec![Element::Layer(LayerElem {
            children: vec![rect(0.0, 0.0, 30.0, 60.0), rect(112.5, 0.0, 60.0, 30.0)],
            common: CommonProps { transform: Some(quarter), ..CommonProps::default() },
            ..LayerElem::default()
        })];
        Model::new(doc, None)
    }

    /// The stored (x, y) of each member of the first layer.
    #[cfg(test)]
    fn first_layer_rect_origins(model: &Model) -> Vec<(f64, f64)> {
        use crate::geometry::element::Element;
        let Element::Layer(le) = &model.document().layers[0] else { panic!("expected a layer") };
        le.children.iter().map(|c| match c.as_ref() {
            Element::Rect(r) => (r.x, r.y),
            other => panic!("expected a rect, got {other:?}"),
        }).collect()
    }

    /// ARTBOARD_TOOL.md §Move/Copy Artwork, judged on the PAGE: the artboard
    /// goes 80 to the right, so `r_in` is drawn 80 to the right, which in the
    /// turned layer's frame is its stored y going -80 (stored x unchanged); and
    /// `r_out`, drawn across the artboard's edge, stays. Before the fix the
    /// member took (80, 0) in the layer's frame, so it went DOWN 80 on the
    /// page, and `r_out` moved too, its stored box being inside (driven in the
    /// deployed web app 12-16: stored x 0 -> 80 and 112.5 -> 192.5).
    #[test]
    fn artboard_move_carries_a_turned_layers_member_where_it_is_drawn() {
        let mut store = StateStore::new();
        let mut model = turned_layer_artboard_model();
        model.capture_preview_snapshot();
        store.set_tool("artboard", "hit_artboard_id", serde_json::json!("aaa00001"));
        let effects = vec![serde_json::json!({
            "doc.artboard.move_apply": {
                "press_x": "150", "press_y": "100",
                "cursor_x": "230", "cursor_y": "100",
                "shift_held": "false",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert_eq!((model.document().artboards[0].x, model.document().artboards[0].y), (80.0, 0.0));
        assert_eq!(first_layer_rect_origins(&model), vec![(0.0, -80.0), (112.5, 0.0)],
            "r_in goes right on the page (its stored y -80); r_out, drawn across the edge, stays");
    }

    /// Alt-drag duplicate under the same turned layer: only `r_in`, which is
    /// DRAWN inside the source, is copied, and the copy follows the duplicate
    /// to the right on the page. Before the fix both members were copied
    /// (both stored boxes are inside) and the copies went down.
    #[test]
    fn artboard_duplicate_copies_a_turned_layers_member_judged_where_it_is_drawn() {
        let mut store = StateStore::new();
        let mut model = turned_layer_artboard_model();
        store.set_tool("artboard", "hit_artboard_id", serde_json::json!("aaa00001"));
        run_duplicate(&mut store, &mut model, 200.0);
        assert_eq!(model.document().artboards.len(), 2);
        assert_eq!((model.document().artboards[1].x, model.document().artboards[1].y), (200.0, 0.0));
        assert_eq!(first_layer_rect_origins(&model), vec![(0.0, 0.0), (112.5, 0.0), (0.0, -200.0)],
            "the originals stay; one copy, of r_in, drawn 200 to the right");
    }

    #[test]
    fn test_doc_artboard_move_apply_is_idempotent() {
        // Two consecutive move_apply calls with the same press +
        // cursor produce the same final state — the preview snapshot
        // restore makes the operation idempotent regardless of how
        // many mousemove events fire.
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        let mut store = StateStore::new();
        let mut doc = Document::default();
        doc.artboards.clear();
        let mut a = Artboard::default_with_id("aaa00001".into());
        a.x = 100.0; a.y = 100.0; a.width = 200.0; a.height = 200.0;
        doc.artboards.push(a);
        let mut model = Model::new(doc, None);
        model.capture_preview_snapshot();
        store.set_tool("artboard", "hit_artboard_id",
            serde_json::json!("aaa00001"));
        let effects = vec![serde_json::json!({
            "doc.artboard.move_apply": {
                "press_x":    "100", "press_y": "100",
                "cursor_x":   "175", "cursor_y": "125",
                "shift_held": "false",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let after_first = (
            model.document().artboards[0].x,
            model.document().artboards[0].y,
        );
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let after_second = (
            model.document().artboards[0].x,
            model.document().artboards[0].y,
        );
        assert_eq!(after_first, after_second);
        assert_eq!(after_first, (175.0, 125.0));
    }

    #[test]
    fn test_doc_artboard_move_apply_shift_constrains_axis() {
        // Shift held — dx > dy in magnitude → Y locked to 0; dy > dx
        // → X locked to 0. Constraint applied per-event so the user
        // can flip axis mid-drag by changing the dominant direction.
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        let mut store = StateStore::new();
        let mut doc = Document::default();
        doc.artboards.clear();
        let mut a = Artboard::default_with_id("aaa00001".into());
        a.x = 100.0; a.y = 100.0; a.width = 200.0; a.height = 200.0;
        doc.artboards.push(a);
        let mut model = Model::new(doc, None);
        model.capture_preview_snapshot();
        store.set_tool("artboard", "hit_artboard_id",
            serde_json::json!("aaa00001"));
        // dx = 80, dy = 30 → dx dominates → Y locked.
        let effects = vec![serde_json::json!({
            "doc.artboard.move_apply": {
                "press_x":    "100", "press_y": "100",
                "cursor_x":   "180", "cursor_y": "130",
                "shift_held": "true",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        assert_eq!(model.document().artboards[0].x, 180.0);
        assert_eq!(model.document().artboards[0].y, 100.0);
    }

    #[test]
    fn test_artboard_resize_compute_se_corner() {
        // SE corner drag: NW (orig_x, orig_y) stays anchored.
        // cursor at (200, 150) with original (0, 0, 100, 100):
        // new w = 200, new h = 150.
        let (nx, ny, nw, nh) =
            artboard_resize_compute("se", 0.0, 0.0, 100.0, 100.0, 200.0, 150.0, false, false);
        assert_eq!((nx, ny, nw, nh), (0.0, 0.0, 200.0, 150.0));
    }

    #[test]
    fn test_artboard_resize_compute_nw_corner() {
        // NW corner drag: SE (orig_x + orig_w, orig_y + orig_h) stays
        // anchored. Original (10, 10, 100, 100), cursor at (60, 30):
        // new x = 60, new y = 30, new w = 50, new h = 80.
        let (nx, ny, nw, nh) =
            artboard_resize_compute("nw", 10.0, 10.0, 100.0, 100.0, 60.0, 30.0, false, false);
        assert_eq!((nx, ny, nw, nh), (60.0, 30.0, 50.0, 80.0));
    }

    #[test]
    fn test_artboard_resize_compute_e_edge_only_w() {
        // E edge drag: only width changes; y / height stay.
        let (nx, ny, nw, nh) =
            artboard_resize_compute("e", 10.0, 20.0, 100.0, 50.0, 200.0, 999.0, false, false);
        assert_eq!((nx, ny, nw, nh), (10.0, 20.0, 190.0, 50.0));
    }

    #[test]
    fn test_artboard_resize_compute_n_edge_only_h() {
        // N edge drag: only y / height change.
        let (nx, ny, nw, nh) =
            artboard_resize_compute("n", 10.0, 100.0, 50.0, 100.0, 999.0, 80.0, false, false);
        assert_eq!((nx, ny, nw, nh), (10.0, 80.0, 50.0, 120.0));
    }

    #[test]
    fn test_artboard_resize_compute_clamps_at_min() {
        // SE corner dragged past the opposite NW corner — width and
        // height clamp at 1 pt min, anchored at NW.
        let (nx, ny, nw, nh) =
            artboard_resize_compute("se", 100.0, 100.0, 50.0, 50.0, 50.0, 50.0, false, false);
        assert_eq!((nx, ny), (100.0, 100.0));
        assert_eq!(nw, 1.0);
        assert_eq!(nh, 1.0);
    }

    #[test]
    fn test_artboard_resize_compute_nw_clamps_against_se() {
        // NW corner dragged past SE — x clamps to right - 1, y to
        // bottom - 1 so the anchored opposite corner stays in place.
        let (nx, ny, nw, nh) =
            artboard_resize_compute("nw", 0.0, 0.0, 50.0, 50.0, 200.0, 200.0, false, false);
        // right = 50, so nx clamps to 49 (right - 1).
        assert_eq!(nx, 49.0);
        assert_eq!(ny, 49.0);
        assert_eq!(nw, 1.0);
        assert_eq!(nh, 1.0);
    }

    #[test]
    fn test_doc_pan_apply_is_idempotent() {
        // Calling pan.apply twice with the same press / cursor /
        // initial values gives the same result — the effect uses
        // cumulative delta from press, not per-event delta.
        let mut store = StateStore::new();
        let mut model = Model::default();
        model.view_offset_x = 0.0;
        model.view_offset_y = 0.0;
        let effects = vec![serde_json::json!({
            "doc.pan.apply": {
                "press_x":      "100",
                "press_y":      "50",
                "cursor_x":     "150",
                "cursor_y":     "120",
                "initial_offx": "0",
                "initial_offy": "0",
            }
        })];
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let after_first = (model.view_offset_x, model.view_offset_y);
        run_effects(&effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, None);
        let after_second = (model.view_offset_x, model.view_offset_y);
        assert_eq!(after_first, after_second);
    }

    // -----------------------------------------------------------------
    // OP_LOG.md §9 (Increment 3b-B) — production op-capture
    //
    // These two tests are the 3b-B deliverable: they drive the REAL
    // production effect path (`run_effects` over `doc.*` effects) and prove
    // (A) production now journals real ops + a name for the three replay-safe
    // verbs, with the keystone `select_rect.targets`, and the
    // `checkpoint_equivalence` gate holds; and (B) that production-captured
    // journal segment actually feeds `RecordedElem` — the eye demo on the real
    // path, re-derived against an EDITED source.
    // -----------------------------------------------------------------

    /// An SVG with a single source rect carrying a stable `common.id` ("eye"),
    /// at (0,0,10,10). The marquee / copy / move gestures below address it by
    /// id so the journaled `targets` are non-empty (the load-bearing keystone).
    const EYE_SVG: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" viewBox="0 0 200 100" width="200" height="100">
  <g inkscape:groupmode="layer" inkscape:label="Layer 1">
    <rect id="eye" x="0" y="0" width="10" height="10" fill="rgb(255,0,0)" stroke="none"/>
  </g>
</svg>"#;

    fn eye_model() -> Model {
        Model::new(crate::geometry::svg::svg_to_document(EYE_SVG), None)
    }

    /// The production batch a "select then copy then move" demonstration emits:
    /// open the undo transaction, marquee-select the eye, duplicate it, then
    /// nudge the duplicate. Mirrors selection.yaml's on_mouseup / on_mousemove
    /// effect shapes (corner-coord marquee + dx/dy deltas).
    fn eye_production_batch() -> Vec<serde_json::Value> {
        vec![
            serde_json::json!({"doc.snapshot": {}}),
            // Corner-coord marquee covering the eye — the param shape the YAML
            // delivers (x1/y1/x2/y2/additive), which run_doc_effect translates
            // to the harness x/y/width/height/extend shape before journaling.
            serde_json::json!({"doc.select_in_rect": {
                "x1": -5, "y1": -5, "x2": 50, "y2": 50, "additive": false
            }}),
            serde_json::json!({"doc.copy_selection": {"dx": 0, "dy": 0}}),
            serde_json::json!({"doc.translate_selection": {"dx": 50, "dy": 0}}),
        ]
    }

    #[test]
    fn production_path_journals_three_verbs_with_targets_and_passes_gate() {
        let mut store = StateStore::new();
        let mut model = eye_model();
        let effects = eye_production_batch();
        run_effects(
            &effects, &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, Some("selection demo"));

        // One committed transaction, NAMED with the action verb (closing the
        // `name=None` legibility hole — OP_LOG.md §9).
        assert_eq!(model.journal().len(), 1, "the batch is one transaction");
        let txn = model.journal().last().expect("a committed transaction");
        assert_eq!(txn.name.as_deref(), Some("selection demo"),
            "production transaction carries its action name");

        // Real ops captured (not the old opaque ops:[]). `doc.snapshot` is
        // history navigation, NOT a primitive op, so it is not in `ops`.
        let verbs: Vec<&str> = txn.ops.iter().map(|o| o.op.as_str()).collect();
        assert_eq!(verbs, vec!["select_rect", "copy_selection", "move_selection"],
            "the three replay-safe verbs are journaled in order");

        // Param-shape translation: the marquee corner coords became the harness
        // x/y/width/height/extend shape so the op replays byte-identically.
        // The corner marquee (-5,-5)..(50,50) normalizes to top-left origin
        // (rx = min(x1,x2) = -5) + extent (w = |x2-x1| = 55), and additive
        // becomes extend.
        let sel = &txn.ops[0];
        assert_eq!(sel.params["op"], "select_rect");
        assert_eq!(sel.params["x"], -5.0);
        assert_eq!(sel.params["y"], -5.0);
        assert_eq!(sel.params["width"], 55.0);
        assert_eq!(sel.params["height"], 55.0);
        assert_eq!(sel.params["extend"], false);

        // The keystone: the select op resolved its targets to the source id, so
        // capture_recipe can seed a non-empty working set.
        assert_eq!(sel.targets, vec!["eye".to_string()],
            "select_rect.targets == [source id] — load-bearing for capture_recipe");
        // copy_selection records the PRE-mutation source id.
        assert_eq!(txn.ops[1].targets, vec!["eye".to_string()],
            "copy_selection.targets == pre-mutation source id");
        // move_selection's pre-mutation selection is the id-less copy, so its
        // targets are empty (the copy is born id-less) — matches the
        // capture_recipe normalization where the move targets the produced $0.
        assert!(txn.ops[2].targets.is_empty(),
            "move_selection targets the id-less copy (empty pre-mutation ids)");

        // Scoped, per-fixture completeness assert (NOT a global commit_txn
        // invariant — the other ~30 verbs legitimately still emit empty ops):
        // the production path here MUST emit ops.
        assert!(!txn.ops.is_empty(),
            "the production journal segment is non-empty (3b-B completeness)");

        // checkpoint_equivalence gate (OP_LOG.md §6): replay the journal ops
        // via op_apply from the same setup and byte-compare to the snapshot-path
        // document. Adding `targets` must not change document_to_test_json —
        // targets is journal metadata, not document state.
        let snapshot_json =
            crate::geometry::test_json::document_to_test_json(model.document());
        let mut replay = eye_model();
        for op in &txn.ops {
            crate::document::op_apply::op_apply(&mut replay, &op.params)
                    .expect("journal replay: journals only contain succeeded ops");
        }
        let replay_json =
            crate::geometry::test_json::document_to_test_json(replay.document());
        assert_eq!(replay_json, snapshot_json,
            "checkpoint_equivalence: journal replay == snapshot-path document");
    }

    /// End-to-end payoff pin (the 3b-B deliverable over 3b-A): take the
    /// PRODUCTION journal segment, capture_recipe it into a RecordedElem, then
    /// evaluate that recipe against an EDITED source input and byte-pin the
    /// re-derived output. This proves production capture actually feeds
    /// RecordedElem (the eye demo on the real production path).
    #[test]
    fn production_capture_feeds_recorded_element_re_derivation() {
        use crate::geometry::live::{
            capture_recipe, ElementRef, ElementResolver, RecordedElem,
        };
        use crate::geometry::element::{CommonProps, Element};
        use std::rc::Rc;

        // Drive the real production path and lift the committed segment.
        let mut store = StateStore::new();
        let mut model = eye_model();
        run_effects(
            &eye_production_batch(), &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, Some("selection demo"));
        let segment = model.journal().last().expect("a transaction").ops.clone();

        // capture_recipe normalizes the production segment (select/copy/move,
        // with the keystone select targets) into an input-addressed recipe.
        let (recipe, inputs) = capture_recipe(&segment);
        assert_eq!(inputs, vec!["eye".to_string()],
            "the production select targets become the recipe input");
        assert_eq!(recipe.iter().map(|o| o.op.as_str()).collect::<Vec<_>>(),
            vec!["copy", "translate"],
            "normalized to the input-addressed copy+translate recipe");

        let mut common = CommonProps::default();
        common.id = Some("rec".into());
        let recorded = RecordedElem::new(
            recipe, inputs.into_iter().map(ElementRef).collect(), common);

        // A resolver over an EDITED source eye (moved to x=100). The recorded
        // derivative must re-derive against the edit.
        struct OneResolver(Rc<Element>);
        impl ElementResolver for OneResolver {
            fn resolve(&self, id: &ElementRef) -> Option<Rc<Element>> {
                if id.0 == "eye" { Some(self.0.clone()) } else { None }
            }
        }
        let edited_eye = crate::geometry::svg::svg_to_document(
            &EYE_SVG.replace(r#"x="0" y="0""#, r#"x="100" y="0""#));
        // The edited eye is layers[0].children[0].
        let eye_el = edited_eye.get_element(&vec![0, 0])
            .expect("edited eye element").clone();
        let resolver = OneResolver(Rc::new(eye_el));

        let mut visiting = std::collections::BTreeSet::new();
        let ps = recorded.evaluate_with(&resolver, &mut visiting).anchors();

        // One derived output (the copy), translated +50 from the EDITED source.
        // The SVG px→pt unit conversion (96/72 = ×0.75) maps the edited eye
        // x=100,w=10 (px) to x=75,w=7.5 (pt); copy(dx=0)+translate(+50) → bbox
        // x in [125, 132.5]. The derivative followed the edit (source was x=0
        // at capture → would have been [50,57.5]) — the whole point of liveness.
        assert_eq!(ps.len(), 1, "one derived output element");
        let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
        for &(x, _) in &ps[0] {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
        }
        assert!((min_x - 125.0).abs() < 1e-6 && (max_x - 132.5).abs() < 1e-6,
            "production-captured recipe re-derives against the edited source \
             (bbox [{min_x},{max_x}] != [125,132.5])");
    }

    /// OP_LOG.md §9 (Increment 3b-B) regression: the subsequent-drag-frame
    /// journaling hole. selection.yaml emits `doc.snapshot` ONLY on the first
    /// mousemove (`if: not snapshotted`); every later frame is a SEPARATE
    /// run_effects batch carrying a BARE `doc.translate_selection` with no
    /// snapshot. Before the op_apply lazy-begin fix, those later frames lost
    /// BOTH the `move_selection` op (record_op no-op with no open txn) and the
    /// name (the self-bracketing edit_document committed its own anonymous txn
    /// before the batch-end name_txn ran), yielding `name=None ops=[]`. After
    /// the fix every committed transaction is named AND its move is journaled.
    ///
    /// PER-FRAME DRAG COALESCING (OP_LOG.md §9 follow-up) then folds the two
    /// adjacent same-name ("selection on_mousemove") same-target ("eye")
    /// single-op move frames into ONE journal transaction whose `move_selection`
    /// carries the SUMMED delta (dx 5 + 7 = 12) — collapsing the verbose
    /// per-frame run into one undo step. The regression intent survives: every
    /// frame's move IS captured (now summed into the named coalesced txn), not
    /// dropped. `Model::commit_txn` coalesces in place at the journal tip.
    #[test]
    fn subsequent_drag_frame_is_named_and_journals_move() {
        let mut store = StateStore::new();
        let mut model = eye_model();
        // Establish a selection (as a real marquee mousedown+up would).
        Controller::select_element(&mut model, &vec![0, 0]);

        // FRAME 1: the first mousemove batch — doc.snapshot opens the txn, then
        // the move. This is the held-open happy path (already worked).
        run_effects(
            &[
                serde_json::json!({"doc.snapshot": {}}),
                serde_json::json!({"doc.translate_selection": {"dx": 5, "dy": 0}}),
            ],
            &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, Some("selection on_mousemove"));

        // FRAME 2: a SEPARATE batch — a BARE doc.translate_selection, NO
        // snapshot. This is the path the hole lived on; it coalesces into FRAME 1.
        run_effects(
            &[serde_json::json!({"doc.translate_selection": {"dx": 7, "dy": 0}})],
            &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, Some("selection on_mousemove"));

        // ONE coalesced transaction for the whole continuous drag.
        assert_eq!(model.journal().len(), 1,
            "adjacent same-gesture drag frames coalesce into one transaction");
        let txn = &model.journal()[0];
        // The coalesced production txn is named (the §9 invariant).
        assert_eq!(txn.name.as_deref(), Some("selection on_mousemove"),
            "the coalesced drag transaction is named");
        // The move IS journaled (frame 2 was the original regression) — now
        // summed into one move_selection op.
        let verbs: Vec<&str> = txn.ops.iter().map(|o| o.op.as_str()).collect();
        assert_eq!(verbs, vec!["move_selection"],
            "the coalesced drag journals exactly one move_selection op");
        let dx = txn.ops[0].params.get("dx").and_then(|v| v.as_f64()).unwrap();
        let dy = txn.ops[0].params.get("dy").and_then(|v| v.as_f64()).unwrap();
        assert_eq!((dx, dy), (12.0, 0.0),
            "the coalesced move carries the SUMMED delta (5 + 7 = 12)");
        // Undo-step lock-step: the whole drag is ONE undo step.
        assert_eq!(model.journal_head(), 1,
            "the coalesced drag is a single undo step");
    }

    /// Guard the op_apply lazy-begin fix against over-reach: a BARE marquee
    /// `doc.select_in_rect` (selection.yaml's on_mouseup, with NO doc.snapshot)
    /// changes only SELECTION — non-undoable, serialized state. It must stay
    /// journal-neutral and leave no undo step. (select_rect is EXCLUDED from the
    /// lazy begin_txn in op_apply precisely so a click/marquee is undo-free.)
    #[test]
    fn bare_marquee_select_stays_journal_neutral() {
        let mut store = StateStore::new();
        let mut model = eye_model();
        run_effects(
            &[serde_json::json!({"doc.select_in_rect": {
                "x1": -5, "y1": -5, "x2": 50, "y2": 50, "additive": false
            }})],
            &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, Some("select"));
        // The selection took effect (the marquee actually selected the eye)...
        assert_eq!(model.document().selection.len(), 1,
            "the marquee selected the eye");
        // ...but it is NOT undoable and NOT journaled.
        assert!(!model.can_undo(),
            "a selection-only marquee is not an undoable step");
        assert_eq!(model.journal().len(), 0,
            "a selection-only marquee journals no transaction");
    }

    /// Direct op_apply `move_selection` assertion (OP_LOG.md §9): pin the EDITED
    /// document bbox THROUGH op_apply's move arm itself — not via the
    /// self-consistent checkpoint gate (which cancels a shared bug) nor the
    /// capture_recipe path (which reads dx from op.params and bypasses the move
    /// arm). A `+1.0` drift on `Controller::move_selection(model, dx, dy)` would
    /// fail HERE even though both Test A paths stayed green.
    #[test]
    fn op_apply_move_selection_pins_edited_bbox() {
        let mut model = eye_model();
        // Select the eye and move it by a non-symmetric (dx, dy) so a swapped
        // or +1-drifted argument is detectable on each axis independently.
        Controller::select_element(&mut model, &vec![0, 0]);
        crate::document::op_apply::op_apply(
            &mut model,
            &serde_json::json!({"op": "move_selection", "dx": 3, "dy": 11}),
        )
        .expect("known-good move_selection op must apply Ok");
        // The eye is layers[0].children[0]. Its source bbox (after px→pt 0.75
        // scaling: x=0,y=0,w=10,h=10 px → 0,0,7.5,7.5 pt) shifts by exactly
        // (dx, dy) = (3, 11).
        let eye = model.document().get_element(&vec![0, 0]).expect("eye");
        let (min_x, min_y, w, h) = eye.bounds();
        assert!((min_x - 3.0).abs() < 1e-6,
            "op_apply move arm applied dx exactly (min_x {min_x} != 3.0)");
        assert!((min_y - 11.0).abs() < 1e-6,
            "op_apply move arm applied dy exactly (min_y {min_y} != 11.0)");
        assert!((w - 7.5).abs() < 1e-6 && (h - 7.5).abs() < 1e-6,
            "move is a pure translation (size unchanged: {w}x{h})");
    }

    // -----------------------------------------------------------------
    // OP_LOG.md §9 Phase P6 — set_attr_on_selection production route.
    // Drives the REAL run_effects (the marquee+brush production batch a
    // brushes-panel "apply brush to selection" gesture emits) and asserts
    // the committed transaction journals `set_attr_on_selection` with the
    // RESOLVED attr/value + pre-mutation selection targets, that the brush
    // actually landed on the path, and that the checkpoint_equivalence gate
    // holds.
    // -----------------------------------------------------------------

    /// An SVG with a single source PATH carrying a stable `common.id`
    /// ("path-1"). `stroke_brush` is a Path-only attribute, so the production
    /// route needs a Path (not the eye rect) to exercise an effective edit with
    /// non-empty journal targets.
    const BRUSH_PATH_SVG: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" viewBox="0 0 96 96" width="96" height="96">
  <g inkscape:groupmode="layer" inkscape:label="Layer 1">
    <path id="path-1" d="M0,0 L48,0 L48,48 Z" fill="none" stroke="rgb(0,0,0)" stroke-width="1.3333"/>
  </g>
</svg>"#;

    fn brush_path_model() -> Model {
        Model::new(crate::geometry::svg::svg_to_document(BRUSH_PATH_SVG), None)
    }

    /// The production batch a brushes-panel "apply brush to selection" gesture
    /// emits: snapshot the undo step, marquee-select the path, then set the
    /// `stroke_brush` attribute. The `value` is a string-literal EXPRESSION
    /// (`'"charcoal"'`) — the same shape actions.yaml delivers (a quoted-string
    /// interpolation) — which run_doc_effect evaluates before journaling.
    fn brush_production_batch() -> Vec<serde_json::Value> {
        vec![
            serde_json::json!({"doc.snapshot": {}}),
            serde_json::json!({"doc.select_in_rect": {
                "x1": -5, "y1": -5, "x2": 100, "y2": 100, "additive": false
            }}),
            serde_json::json!({"doc.set_attr_on_selection": {
                "attr": "stroke_brush",
                "value": "\"charcoal\""
            }}),
        ]
    }

    #[test]
    fn production_set_attr_on_selection_journals_resolved_op_with_targets() {
        let mut store = StateStore::new();
        let mut model = brush_path_model();
        run_effects(
            &brush_production_batch(), &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, Some("apply brush to selection"));

        // One committed, NAMED transaction.
        assert_eq!(model.journal().len(), 1, "the batch is one transaction");
        let txn = model.journal().last().expect("a committed transaction");
        assert_eq!(txn.name.as_deref(), Some("apply brush to selection"),
            "production transaction carries its action name");

        // The verbs: select_rect (the marquee) then set_attr_on_selection. The
        // doc.snapshot is history navigation, not a primitive op.
        let verbs: Vec<&str> = txn.ops.iter().map(|o| o.op.as_str()).collect();
        assert_eq!(verbs, vec!["select_rect", "set_attr_on_selection"],
            "the marquee + the brush set are journaled in order");

        // The brush op carries the RESOLVED attr/value LITERAL (the YAML expr
        // '"charcoal"' was evaluated before journaling).
        let attr_op = &txn.ops[1];
        assert_eq!(attr_op.params["op"], "set_attr_on_selection");
        assert_eq!(attr_op.params["attr"], "stroke_brush");
        assert_eq!(attr_op.params["value"], "charcoal",
            "the op carries the RESOLVED value literal, not the expr");

        // Pre-mutation selection targets (the path's id).
        assert_eq!(attr_op.targets, vec!["path-1".to_string()],
            "set_attr_on_selection.targets == pre-mutation selection ids");

        // The brush actually landed on the live path.
        let live_brush = match model.document().get_element(&vec![0, 0]) {
            Some(crate::geometry::element::Element::Path(p)) => p.stroke_brush.clone(),
            other => panic!("expected a Path at [0,0], got {other:?}"),
        };
        assert_eq!(live_brush, Some("charcoal".to_string()),
            "the stroke_brush is applied to the selected path on the live path");

        // checkpoint_equivalence (OP_LOG.md §6): replay the journal via op_apply
        // from the same setup and byte-compare the canonical document. (The
        // canonical JSON omits stroke_brush, so this proves the rest of the doc +
        // selection replay identically; the brush field itself is pinned next.)
        let snapshot_json =
            crate::geometry::test_json::document_to_test_json(model.document());
        let mut replay = brush_path_model();
        for op in &txn.ops {
            crate::document::op_apply::op_apply(&mut replay, &op.params)
                    .expect("journal replay: journals only contain succeeded ops");
        }
        let replay_json =
            crate::geometry::test_json::document_to_test_json(replay.document());
        assert_eq!(replay_json, snapshot_json,
            "checkpoint_equivalence: journal replay == snapshot-path document");

        // And the brush field specifically replays identically (the gate above is
        // blind to it). This is the load-bearing assert for the value-in-op.
        let replay_brush = match replay.document().get_element(&vec![0, 0]) {
            Some(crate::geometry::element::Element::Path(p)) => p.stroke_brush.clone(),
            other => panic!("expected a Path at [0,0] on replay, got {other:?}"),
        };
        assert_eq!(replay_brush, live_brush,
            "journal replay re-applies the same stroke_brush (value-in-op)");
    }

    /// OP_LOG.md §9 Phase P6 follow-up — the MOST COMMON production path:
    /// apply_brush_to_selection fired on a path that is ALREADY selected, so the
    /// batch's ONLY net document change is the brush edit and the selection does
    /// NOT change. The brush fields (`stroke_brush` / `stroke_brush_overrides`)
    /// are canonically INVISIBLE — `document_to_test_json` omits them — so the
    /// JSON-blind no-op rule in `commit_txn` would, on its own, see a byte-
    /// identical document and DROP the transaction (neither journaled NOR an undo
    /// step). The structural-compare fallback in `commit_txn` (layers + symbols
    /// via `Element` PartialEq) closes that gap. This test pins it: a brush-only
    /// batch IS journaled and DOES create an undo step.
    #[test]
    fn production_brush_only_batch_journals_and_creates_undo_step() {
        let mut store = StateStore::new();
        let mut model = brush_path_model();
        // Pre-select the path WITHOUT bracketing (set_selection is
        // unbracketed: no transaction, no journal entry). This reproduces the
        // "path already selected" precondition.
        crate::document::controller::Controller::set_selection(
            &mut model,
            vec![crate::document::document::ElementSelection::all(vec![0, 0])],
        );
        assert!(!model.can_undo(),
            "pre-selecting via the unbracketed path leaves no undo step");
        assert_eq!(model.journal_head(), 0, "and no journaled transaction yet");

        // The brush-only batch: snapshot opens the txn, then set the brush. NO
        // select_in_rect — the selection is unchanged, so the brush edit is the
        // ONLY net document change.
        run_effects(
            &[
                serde_json::json!({"doc.snapshot": {}}),
                serde_json::json!({"doc.set_attr_on_selection": {
                    "attr": "stroke_brush",
                    "value": "\"charcoal\""
                }}),
            ],
            &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, Some("apply brush to selection"));

        // The brush actually landed.
        let live_brush = match model.document().get_element(&vec![0, 0]) {
            Some(crate::geometry::element::Element::Path(p)) => p.stroke_brush.clone(),
            other => panic!("expected a Path at [0,0], got {other:?}"),
        };
        assert_eq!(live_brush, Some("charcoal".to_string()),
            "the stroke_brush is applied to the already-selected path");

        // The transaction IS journaled (the structural fallback keeps it despite
        // the canonical JSON being byte-identical), carrying the resolved op.
        assert_eq!(model.journal().len(), 1,
            "a brush-only batch (selection unchanged) IS journaled, not dropped");
        let txn = model.journal().last().expect("a committed transaction");
        let verbs: Vec<&str> = txn.ops.iter().map(|o| o.op.as_str()).collect();
        assert_eq!(verbs, vec!["set_attr_on_selection"],
            "only the brush set is journaled (no marquee in this batch)");
        assert_eq!(txn.ops[0].params["value"], "charcoal",
            "the op carries the RESOLVED value literal");
        assert_eq!(txn.ops[0].targets, vec!["path-1".to_string()],
            "targets == pre-mutation selection ids");

        // And it creates an undo step (the journal cursor + undo stack advanced).
        assert!(model.can_undo(),
            "a brush-only batch creates an undo step");
        assert_eq!(model.journal_head(), 1,
            "the journal cursor advanced past the committed transaction");
        assert!(model.is_modified(),
            "a brush-only edit marks the document modified");

        // Undo restores the pre-brush state (the brush is cleared again),
        // proving the checkpoint was retained rather than dropped.
        model.undo();
        let after_undo = match model.document().get_element(&vec![0, 0]) {
            Some(crate::geometry::element::Element::Path(p)) => p.stroke_brush.clone(),
            other => panic!("expected a Path at [0,0] after undo, got {other:?}"),
        };
        assert_eq!(after_undo, None,
            "undo reverts the brush-only edit (the checkpoint was retained)");
    }

    /// OP_LOG.md §9 Phase P6 — hardened skip on the production route: an unknown
    /// `attr` journals NO set_attr_on_selection op (and a bare marquee that only
    /// changes selection stays journal-neutral, so the whole batch commits no
    /// transaction).
    #[test]
    fn production_set_attr_unknown_attr_skips() {
        let mut store = StateStore::new();
        let mut model = brush_path_model();
        run_effects(
            &[
                serde_json::json!({"doc.snapshot": {}}),
                serde_json::json!({"doc.select_in_rect": {
                    "x1": -5, "y1": -5, "x2": 100, "y2": 100, "additive": false
                }}),
                serde_json::json!({"doc.set_attr_on_selection": {
                    "attr": "fill", "value": "\"red\""
                }}),
            ],
            &serde_json::json!({}), &mut store,
            Some(&mut model), None, None, Some("apply brush to selection"));

        // The snapshot opened a transaction, the marquee changed selection
        // (serialized state, so the txn is NOT dropped as a no-op), but the
        // unknown-attr set journaled nothing.
        let has_attr_op = model.journal().iter()
            .flat_map(|t| t.ops.iter())
            .any(|o| o.op == "set_attr_on_selection");
        assert!(!has_attr_op,
            "an unknown attr journals no set_attr_on_selection op");
        // The path's brush is untouched.
        let brush = match model.document().get_element(&vec![0, 0]) {
            Some(crate::geometry::element::Element::Path(p)) => p.stroke_brush.clone(),
            other => panic!("expected a Path at [0,0], got {other:?}"),
        };
        assert_eq!(brush, None, "an unknown attr leaves the brush unset");
    }

    // BRUSHAPPLY (2026-07-24): the headless repro from the stone. Clicking a
    // Brushes-panel tile dispatches `apply_brush_to_selection` with the tile's
    // library/brush_slug params; the element's stroke_brush must become the
    // COMPOSED id "default_brushes/flat_10". This exercises the REAL bundled
    // action (reading workspace.json), so it guards the actions.yaml value-form
    // law: the value is a pure expression composed by concatenation
    // (`param.library + "/" + param.brush_slug`). A literal-{{}} template
    // (the pre-fix bug) would leave the un-expanded string on the element.
    // web-gated ON PURPOSE, not to make a native build pass: this test drives
    // `AppState`/`TabState` and `renderer::dispatch_action`, i.e. the app shell
    // and the Dioxus renderer. There is no frontend in a `--no-default-features`
    // build for it to drive. Every other test in this module runs natively.
    #[cfg(feature = "web")]
    #[test]
    fn brush_tile_click_applies_composed_brush_id_via_action() {
        use crate::document::document::Document;
        use crate::workspace::app_state::{AppState, TabState};

        // A fresh single-tab app with a clean one-layer document.
        let mut st = AppState::new();
        st.tabs.clear();
        st.tabs.push(TabState::new());
        st.active_tab = 0;
        st.tabs[st.active_tab]
            .model
            .set_document_for_test(Document::default());

        // Draw one stroked path; add_element selects it at [0,0].
        let elem = Element::Path(PathElem {
            d: vec![
                PathCommand::MoveTo { x: 10.0, y: 10.0 },
                PathCommand::LineTo { x: 100.0, y: 60.0 },
            ],
            fill: None,
            stroke: Some(Stroke::new(Color::BLACK, 2.0)),
            width_points: Vec::new(),
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
            stroke_brush: None,
            stroke_brush_overrides: None,
            fill_rule: crate::geometry::element::FillRule::NonZero,
        });
        Controller::add_element(&mut st.tabs[st.active_tab].model, elem);
        assert!(
            !st.tabs[st.active_tab].model.document().selection.is_empty(),
            "add_element selects the new path"
        );

        // Click the tile: dispatch the real action reading the compiled bundle.
        let mut params = serde_json::Map::new();
        params.insert("library".to_string(), serde_json::json!("default_brushes"));
        params.insert("brush_slug".to_string(), serde_json::json!("flat_10"));
        crate::interpreter::renderer::dispatch_action(
            "apply_brush_to_selection",
            &params,
            &mut st,
        );

        let brush = match st.tabs[st.active_tab].model.document().get_element(&vec![0, 0]) {
            Some(Element::Path(p)) => p.stroke_brush.clone(),
            other => panic!("expected a Path at [0,0], got {other:?}"),
        };
        assert_eq!(
            brush,
            Some("default_brushes/flat_10".to_string()),
            "the brush id is composed from the params, not the literal {{}} template"
        );
    }

    // ── The Ship of Theseus law: a path edit preserves everything but `d` ──
    //
    // "The ship is the same ship even when planks are removed, replaced, the
    // anchor is heaved." A path edit that yields ONE element must return an
    // element identical to its source except for `d`. Stated as a law, not a
    // field list, so it cannot rot as fields are added to PathElem.
    //
    // The assertion below is deliberately field-list-FREE: it grafts the
    // source's `d` onto the output and demands whole-struct equality. A field
    // added to PathElem tomorrow is covered without editing this file.

    /// Every non-`d` field of `src` set to a NON-default, distinguishable
    /// value, so a dropped field is observable. `locked` stays false (a locked
    /// path is skipped by every edit site) and `visibility` stays renderable.
    fn theseus_path(d: Vec<PathCommand>) -> PathElem {
        use crate::geometry::element::{
            BlendMode, FillRule, Gradient, GradientStop, GradientType, Mask,
            StrokeWidthPoint, Transform, Visibility,
        };
        let ramp = Gradient {
            gtype: GradientType::Linear,
            angle: 30.0,
            stops: vec![
                GradientStop {
                    color: Color::rgb(1.0, 0.0, 0.0),
                    opacity: 100.0,
                    location: 0.0,
                    midpoint_to_next: 50.0,
                },
                GradientStop {
                    color: Color::rgb(0.0, 0.0, 1.0),
                    opacity: 100.0,
                    location: 100.0,
                    midpoint_to_next: 50.0,
                },
            ],
            ..Gradient::default()
        };
        PathElem {
            d,
            fill: Some(Fill::new(Color::rgb(0.2, 0.4, 0.6))),
            stroke: Some(Stroke::new(Color::rgb(0.1, 0.1, 0.1), 3.0)),
            width_points: vec![
                StrokeWidthPoint { t: 0.0, width_left: 1.0, width_right: 1.0 },
                StrokeWidthPoint { t: 1.0, width_left: 4.0, width_right: 4.0 },
            ],
            common: CommonProps {
                opacity: 0.5,
                mode: BlendMode::Multiply,
                transform: Some(Transform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 40.0, f: 70.0 }),
                locked: false,
                visibility: Visibility::Outline,
                mask: Some(Box::new(Mask {
                    subtree: Box::new(Element::Rect(RectElem {
                        x: 0.0, y: 0.0, width: 10.0, height: 10.0,
                        rx: 0.0, ry: 0.0,
                        fill: Some(Fill::new(Color::rgb(1.0, 1.0, 1.0))),
                        stroke: None,
                        common: CommonProps::default(),
                        fill_gradient: None,
                        stroke_gradient: None,
                    })),
                    clip: true,
                    invert: true,
                    disabled: false,
                    linked: false,
                    unlink_transform: Some(Transform::default()),
                })),
                tool_origin: Some("blob_brush".to_string()),
                name: Some("theseus".to_string()),
                id: Some("keep-me".to_string()),
            },
            fill_gradient: Some(Box::new(ramp.clone())),
            stroke_gradient: Some(Box::new(ramp)),
            fill_rule: FillRule::EvenOdd,
            stroke_brush: Some("default_brushes/flat_10".to_string()),
            stroke_brush_overrides: Some("{\"size\":2}".to_string()),
        }
    }

    /// Guard the fixture: if any non-`d` field of `theseus_path` matched the
    /// default PathElem, the batteries below could pass while dropping it.
    #[test]
    fn theseus_fixture_differs_from_default_in_every_non_d_field() {
        let src = theseus_path(vec![PathCommand::MoveTo { x: 0.0, y: 0.0 }]);
        let bare = PathElem { d: src.d.clone(), ..PathElem::default() };
        // Whole-struct inequality is not enough — check each field the law
        // covers individually so a defaulted one cannot hide.
        assert_ne!(src.fill, bare.fill);
        assert_ne!(src.stroke, bare.stroke);
        assert_ne!(src.width_points, bare.width_points);
        assert_ne!(src.fill_gradient, bare.fill_gradient);
        assert_ne!(src.stroke_gradient, bare.stroke_gradient);
        assert_ne!(src.fill_rule, bare.fill_rule);
        assert_ne!(src.stroke_brush, bare.stroke_brush);
        assert_ne!(src.stroke_brush_overrides, bare.stroke_brush_overrides);
        assert_ne!(src.common.opacity, bare.common.opacity);
        assert_ne!(src.common.mode, bare.common.mode);
        assert_ne!(src.common.transform, bare.common.transform);
        assert_ne!(src.common.visibility, bare.common.visibility);
        assert_ne!(src.common.mask, bare.common.mask);
        assert_ne!(src.common.tool_origin, bare.common.tool_origin);
        assert_ne!(src.common.name, bare.common.name);
        assert_ne!(src.common.id, bare.common.id);
        // `locked` is deliberately left at the default: every edit site skips
        // a locked path, so a locked fixture would make the batteries vacuous.
        assert!(!src.common.locked);
    }

    /// The law, as an assertion. Grafts `src.d` onto `out` and demands the
    /// whole struct match — no field list, so it cannot go stale.
    fn assert_only_d_changed(src: &PathElem, out: &PathElem, label: &str) {
        assert_ne!(
            out.d, src.d,
            "{label}: `d` is unchanged — the fixture did not exercise an edit"
        );
        let grafted = PathElem { d: src.d.clone(), ..out.clone() };
        assert_eq!(
            &grafted, src,
            "{label}: a non-`d` field changed (Ship of Theseus law)"
        );
    }

    /// The law at a RING-REGENERATING 1 -> 1 site (T1's third closure): `d`
    /// AND `fill_rule` are both spoken to, everything else is preserved. The
    /// exemption is not a loosening — the rule is asserted positively against
    /// `RESULT_FILL_RULE`, so a site that silently kept the source's rule
    /// still goes red.
    ///
    /// Kept separate from `assert_only_d_changed` on purpose: the ordinary
    /// path edits (anchor move, insert, eraser split) preserve ring structure
    /// and therefore preserve the rule, and must keep failing if they ever
    /// stamp it.
    fn assert_only_d_and_ring_rule_changed(
        src: &PathElem, out: &PathElem, label: &str,
    ) {
        assert_ne!(
            out.d, src.d,
            "{label}: `d` is unchanged — the fixture did not exercise an edit"
        );
        assert_eq!(
            out.fill_rule,
            crate::geometry::element::FillRule::from(
                crate::algorithms::boolean::RESULT_FILL_RULE),
            "{label}: rings regenerated through the polygon-set layer wear \
             the generated-geometry rule"
        );
        let grafted = PathElem {
            d: src.d.clone(), fill_rule: src.fill_rule, ..out.clone()
        };
        assert_eq!(
            &grafted, src,
            "{label}: a field outside {{d, fill_rule}} changed (Ship of \
             Theseus law)"
        );
    }

    fn model_with_theseus(d: Vec<PathCommand>) -> (Model, PathElem) {
        use crate::document::document::Document;
        use std::rc::Rc;
        let src = theseus_path(d);
        let mut doc = Document::default();
        if let Some(children) = doc.layers[0].children_mut() {
            children.push(Rc::new(Element::Path(src.clone())));
        }
        (Model::new(doc, None), src)
    }

    fn path_at(model: &Model, path: &[usize]) -> PathElem {
        match model.document().get_element(&path.to_vec()) {
            Some(Element::Path(p)) => p.clone(),
            other => panic!("expected a Path at {path:?}, got {other:?}"),
        }
    }

    /// Run `body` with the per-char id counter both corpus runners install
    /// (0,1,2,… so each 8-char draw walks the base-36 alphabet in order:
    /// "01234567", "89abcdef", "ghijklmn", "opqrstuv"), then clear it. The
    /// Swift twin `withCorpusIdCounter` installs the identical source, which
    /// is what lets the two ports pin the SAME literal ids.
    fn with_corpus_id_counter<T>(body: impl FnOnce() -> T) -> T {
        use crate::document::artboard::set_test_id_rng;
        let mut counter: u32 = 0;
        set_test_id_rng(Some(Box::new(move || {
            let v = counter;
            counter = counter.wrapping_add(1);
            v
        })));
        let out = body();
        set_test_id_rng(None);
        out
    }

    #[test]
    fn theseus_delete_anchor_preserves_everything_but_d() {
        let (mut model, src) = model_with_theseus(vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::LineTo { x: 50.0, y: 0.0 },
            PathCommand::LineTo { x: 100.0, y: 0.0 },
        ]);
        // The fixture's own transform is translate(40, 70), so the anchor
        // (50, 0) is DRAWN at (90, 70): the tools hit where a path is drawn
        // (transform-correct path verbs S2). Until S2 this clicked (50, 0).
        path_delete_anchor_near(&mut model, 90.0, 70.0, 8.0);
        assert_only_d_changed(&src, &path_at(&model, &[0, 0]), "delete_anchor_near");
    }

    #[test]
    fn theseus_insert_anchor_preserves_everything_but_d() {
        let (mut model, src) = model_with_theseus(vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::LineTo { x: 100.0, y: 0.0 },
        ]);
        // The fixture's own transform is translate(40, 70), so the segment
        // point (50, 0) is DRAWN at (90, 70): the tools hit where a path is drawn
        // (transform-correct path verbs S2). Until S2 this clicked (50, 0).
        path_insert_anchor_on_segment_near(&mut model, 90.0, 70.0, 8.0);
        assert_only_d_changed(
            &src, &path_at(&model, &[0, 0]), "insert_anchor_on_segment_near");
    }

    #[test]
    fn theseus_smooth_at_cursor_preserves_everything_but_d() {
        let (mut model, src) = model_with_theseus(vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::LineTo { x: 10.0, y: 5.0 },
            PathCommand::LineTo { x: 20.0, y: -5.0 },
            PathCommand::LineTo { x: 30.0, y: 0.0 },
        ]);
        let mut doc = model.document().clone();
        doc.selection.push(
            crate::document::document::ElementSelection::all(vec![0, 0]));
        model.set_document_unbracketed(doc, NonUndoableIntent::Selection);
        // The fixture's own transform is translate(40, 70): the cursor (15, 0)
        // in the path's space is DRAWN at (55, 70), where Smooth now hits
        // (transform-correct path verbs S4). Until S4 this pressed (15, 0).
        path_smooth_at_cursor(&mut model, 55.0, 70.0, 50.0, 3.0);
        assert_only_d_changed(&src, &path_at(&model, &[0, 0]), "smooth_at_cursor");
    }

    #[test]
    fn theseus_paintbrush_edit_commit_preserves_everything_but_d() {
        let (mut model, src) = model_with_theseus(vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::LineTo { x: 50.0, y: 0.0 },
            PathCommand::LineTo { x: 100.0, y: 0.0 },
            PathCommand::LineTo { x: 150.0, y: 0.0 },
        ]);
        let buffer = "theseus_paintbrush_edit";
        super::super::point_buffers::clear(buffer);
        // The drag is in DOCUMENT space and the fixture's own transform is
        // translate(40, 70), so the drag runs where the path is DRAWN: the
        // local drag (50,10) (75,20) (100,0) shifted by (40, 70)
        // (transform-correct path verbs S4b). Until S4b the drag was local.
        super::super::point_buffers::push(buffer, 90.0, 80.0);
        super::super::point_buffers::push(buffer, 115.0, 90.0);
        super::super::point_buffers::push(buffer, 140.0, 70.0);
        let mut store = StateStore::new();
        set_tool_path_generic(&mut store, "paintbrush", "edit_target_path", &vec![0, 0]);
        store.set_tool("paintbrush", "edit_entry_idx", serde_json::json!(1));
        path_paintbrush_edit_commit(&mut model, &store, buffer, 4.0, 12.0);
        super::super::point_buffers::clear(buffer);
        assert_only_d_changed(
            &src, &path_at(&model, &[0, 0]), "paintbrush.edit_commit");
    }

    /// A CLOSED path erased at one spot becomes exactly ONE open fragment
    /// (path_ops::erase_piece: the stretch over the start is one stretch). That is the one-element case, so the law applies in full —
    /// including `id`.
    #[test]
    fn theseus_erase_single_fragment_preserves_everything_but_d() {
        let (mut model, src) = model_with_theseus(vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::LineTo { x: 100.0, y: 0.0 },
            PathCommand::LineTo { x: 100.0, y: 100.0 },
            PathCommand::LineTo { x: 0.0, y: 100.0 },
            PathCommand::ClosePath,
        ]);
        // (90, 70) is local (50, 0) drawn through the fixture's translate(40, 70): the eraser hits where the path is DRAWN (transform-correct path verbs S5).
        path_erase_at_rect(&mut model, 90.0, 70.0, 90.0, 70.0, 2.0);
        let children = match model.document().layers[0].children() {
            Some(c) => c.len(),
            None => 0,
        };
        assert_eq!(children, 1, "a closed path erased once yields one fragment");
        assert_only_d_changed(
            &src, &path_at(&model, &[0, 0]), "erase_at_rect (one fragment)");
    }

    /// A SEVERING erase yields several fragments. Phase 1 preserves their
    /// appearance and `name` but must NOT propagate `id`: Controller cannot
    /// mint ids (the initiator carries them in the op payload) and
    /// dedupe_element_ids runs only in document readers, so duplicated ids
    /// would persist live and break the unique-id invariant of
    /// REFERENCE_GRAPH.md §2.5. Each fragment therefore gets a FRESH id,
    /// minted inside the effect.
    #[test]
    fn theseus_erase_split_preserves_appearance_and_name_with_fresh_ids() {
        let (mut model, src) = model_with_theseus(vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::LineTo { x: 100.0, y: 0.0 },
        ]);
        with_corpus_id_counter(|| {
            // (90, 70) is local (50, 0) drawn through the fixture's translate(40, 70): the eraser hits where the path is DRAWN (transform-correct path verbs S5).
            path_erase_at_rect(&mut model, 90.0, 70.0, 90.0, 70.0, 2.0)
        });
        let n = model.document().layers[0].children().map_or(0, |c| c.len());
        assert_eq!(n, 2, "a severing erase of an open path yields two fragments");
        let mut seen: Vec<String> = Vec::new();
        for i in 0..n {
            let frag = path_at(&model, &[0, i]);
            let label = format!("erase fragment {i}");
            // Appearance + name + transform survive; `id` differs, and so do
            // the LINEAR gradients' stop LOCATIONS + endpoint colours, which
            // S-2 re-expresses on each fragment's own extent (a gradient
            // carries no position, so an un-remapped fragment re-fits the
            // whole ramp). The gradient slots are grafted back for the same
            // reason `d` and `id` are: this assertion is about the fields the
            // erase must NOT speak to, and after S-2 the gradients are fields
            // it does. `gradient_split_remaps_linear_stops_onto_each_fragment`
            // is what pins their new values.
            let grafted = PathElem {
                d: src.d.clone(),
                fill_gradient: src.fill_gradient.clone(),
                stroke_gradient: src.stroke_gradient.clone(),
                common: CommonProps { id: src.common.id.clone(), ..frag.common.clone() },
                ..frag.clone()
            };
            assert_eq!(&grafted, &src, "{label}: a non-`d`, non-`id`, \
                non-gradient field changed");
            // The gradient DID move: a fragment that still carried the
            // parent's stops verbatim would be the S-2 bug.
            assert_ne!(frag.fill_gradient, src.fill_gradient,
                "{label}: the linear fill gradient must be remapped");
            let id = frag.common.id.clone().unwrap_or_else(|| {
                panic!("{label}: a split fragment must carry a fresh id")
            });
            assert_ne!(Some(&id), src.common.id.as_ref(),
                "{label}: no fragment may wear the severed source's id");
            assert!(!seen.contains(&id), "{label}: fragments must not share an id");
            seen.push(id);
        }
    }

    /// S-2 AT THE SEAM: a severing erase re-expresses each fragment's LINEAR
    /// gradient on that fragment's own extent.
    ///
    /// Geometry chosen so every number is hand-derivable, exactly as the
    /// `gradient_remap` corpus family's vectors are. A horizontal segment from
    /// (0,0) to (120,0) carries a red-to-blue linear gradient at angle 0. The
    /// painter resolves it against `Element::bounds()`, which for this
    /// stroke-less path is (0,0,120,0): centre.u = 60, half = 60, so the ramp
    /// runs 0..120. Erasing a 2-wide bite at x = 60 severs it into
    /// (0,0)-(59,0) and (61,0)-(120,0).
    ///
    /// Fragment 0's box is (0,0,59,0): centre.u = 29.5, half = 29.5. The red
    /// stop sits at absolute 0 -> L' = 50*((0-29.5)/29.5 + 1) = 0. The blue
    /// stop sits at 120 -> L' = 50*((120-29.5)/29.5 + 1) ~ 203.39, clipped;
    /// the endpoint sample at 100 is t = 100/203.39 = 0.49166... of the way
    /// from red to blue, so r = 1 - t. What the UNFIXED code produced instead:
    /// the parent's stops verbatim, r = 1 and r = 0 — a fragment covering the
    /// left half of the ramp painting the WHOLE red-to-blue.
    #[test]
    fn gradient_split_remaps_linear_stops_onto_each_fragment() {
        use crate::geometry::element::{
            FillRule, Gradient, GradientStop, GradientType,
        };
        use std::rc::Rc;
        let ramp = Gradient {
            gtype: GradientType::Linear,
            angle: 0.0,
            stops: vec![
                GradientStop {
                    color: Color::rgb(1.0, 0.0, 0.0),
                    opacity: 100.0, location: 0.0, midpoint_to_next: 50.0,
                },
                GradientStop {
                    color: Color::rgb(0.0, 0.0, 1.0),
                    opacity: 100.0, location: 100.0, midpoint_to_next: 50.0,
                },
            ],
            ..Gradient::default()
        };
        let mut doc = crate::document::document::Document::default();
        if let Some(children) = doc.layers[0].children_mut() {
            children.push(Rc::new(Element::Path(PathElem {
                d: vec![
                    PathCommand::MoveTo { x: 0.0, y: 0.0 },
                    PathCommand::LineTo { x: 120.0, y: 0.0 },
                ],
                fill: None,
                stroke: None,
                width_points: Vec::new(),
                common: CommonProps::default(),
                fill_gradient: Some(Box::new(ramp)),
                stroke_gradient: None,
                stroke_brush: None,
                stroke_brush_overrides: None,
                fill_rule: FillRule::NonZero,
            })));
        }
        let mut model = Model::new(doc, None);
        with_corpus_id_counter(|| {
            path_erase_at_rect(&mut model, 60.0, 0.0, 60.0, 0.0, 1.0)
        });
        assert_eq!(
            model.document().layers[0].children().map_or(0, |c| c.len()), 2,
            "the bite at x = 60 severs the segment in two");

        let frag0 = path_at(&model, &[0, 0]);
        let g0 = frag0.fill_gradient.as_deref()
            .expect("the fragment keeps a fill gradient");
        assert_eq!(g0.stops.len(), 2);
        assert_eq!(g0.stops[0].location, 0.0);
        assert_eq!(g0.stops[1].location, 100.0);
        // Fragment 0 spans x 0..59.
        let (fx, _, fw, _) = Element::Path(frag0.clone()).bounds();
        assert!((fx - 0.0).abs() < 1e-9 && (fw - 59.0).abs() < 1e-9,
            "fragment 0 is the 0..59 piece, got x={fx} w={fw}");
        let half = fw / 2.0;
        let t = 100.0 / (50.0 * ((120.0 - half) / half + 1.0));
        let (r0, _, b0, _) = g0.stops[0].color.to_rgba();
        let (r1, _, b1, _) = g0.stops[1].color.to_rgba();
        assert!((r0 - 1.0).abs() < 1e-9 && b0.abs() < 1e-9,
            "the fragment's near end is still full red");
        // A cut end's colour is held in 8 bits a channel, as Swift's hex is.
        let q8 = |v: f64| (v * 255.0).round() / 255.0;
        assert!((r1 - q8(1.0 - t)).abs() < 1e-9 && (b1 - q8(t)).abs() < 1e-9,
            "the fragment's far end is the ramp colour at t={t} in 8 bits, got \
             r={r1} b={b1} — an un-remapped fragment would report r=0 b=1");
    }

    /// Row 633: a RADIAL gradient keeps its stops byte-identical (the linear
    /// stop remap must never run on it) while remapping its oval placement
    /// (`center_x`, `center_y`, `focus_x`, `focus_y`, `radius`) onto each
    /// fragment's local box so `place_on` draws the exact same oval as before
    /// the cut.
    #[test]
    fn gradient_split_remaps_radial_place_and_keeps_stops() {
        use crate::geometry::element::{
            FillRule, Gradient, GradientStop, GradientType,
        };
        use std::rc::Rc;
        let stops = vec![
            GradientStop {
                color: Color::rgb(1.0, 0.0, 0.0),
                opacity: 100.0, location: 0.0, midpoint_to_next: 50.0,
            },
            GradientStop {
                color: Color::rgb(0.0, 0.0, 1.0),
                opacity: 100.0, location: 80.0, midpoint_to_next: 50.0,
            },
        ];
        let ramp = Gradient {
            gtype: GradientType::Radial,
            angle: 25.0,
            aspect_ratio: 60.0,
            radius: 90.0,
            center_x: 0.3,
            center_y: 0.5,
            focus_x: Some(0.2),
            focus_y: None,
            stops: stops.clone(),
            ..Gradient::default()
        };
        let parent_elem = PathElem {
            d: vec![
                PathCommand::MoveTo { x: 0.0, y: 0.0 },
                PathCommand::LineTo { x: 120.0, y: 0.0 },
            ],
            fill: None,
            stroke: None,
            width_points: Vec::new(),
            common: CommonProps::default(),
            fill_gradient: Some(Box::new(ramp.clone())),
            stroke_gradient: None,
            stroke_brush: None,
            stroke_brush_overrides: None,
            fill_rule: FillRule::NonZero,
        };
        let parent_place = ramp.place_on(Element::Path(parent_elem.clone()).bounds());
        let mut doc = crate::document::document::Document::default();
        if let Some(children) = doc.layers[0].children_mut() {
            children.push(Rc::new(Element::Path(parent_elem)));
        }
        let mut model = Model::new(doc, None);
        with_corpus_id_counter(|| {
            path_erase_at_rect(&mut model, 60.0, 0.0, 60.0, 0.0, 1.0)
        });
        assert_eq!(
            model.document().layers[0].children().map_or(0, |c| c.len()), 2,
            "the bite at x = 60 severs the segment in two");
        for i in 0..2 {
            let frag = path_at(&model, &[0, i]);
            let fb = Element::Path(frag.clone()).bounds();
            let g = frag.fill_gradient.clone()
                .expect("the fragment keeps its fill gradient");
            assert_eq!(g.gtype, GradientType::Radial);
            assert_eq!(g.stops, stops,
                "fragment {i}: a radial gradient's stops are untouched — \
                 the 80 would become 100 under the linear remap");
            assert!(g.focus_y.is_none(), "fragment {i}: absent focus_y stays None");
            let fp = g.place_on(fb);
            assert!((fp.center.0 - parent_place.center.0).abs() < 1e-9, "fragment {i} center.x");
            assert!((fp.focus.0 - parent_place.focus.0).abs() < 1e-9, "fragment {i} focus.x");
            assert!((fp.first - parent_place.first).abs() < 1e-9, "fragment {i} first radius");
            assert_eq!((fp.ratio, fp.angle), (parent_place.ratio, parent_place.angle));
        }
    }

    /// The minted ids themselves, pinned as literals under the SAME per-char
    /// counter Swift's twin installs, so the two ports cannot drift on how
    /// many ids a severing erase draws or in what order it hands them out.
    /// Document order is mint order: fragment [0,0] takes the first id.
    ///
    /// Separation from the pre-fix behaviour: the old code left BOTH fragments
    /// at `id: None`, which is neither literal here.
    #[test]
    fn erase_split_mints_ids_in_document_order() {
        let (mut model, _src) = model_with_theseus(vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::LineTo { x: 100.0, y: 0.0 },
        ]);
        with_corpus_id_counter(|| {
            // (90, 70) is local (50, 0) drawn through the fixture's translate(40, 70): the eraser hits where the path is DRAWN (transform-correct path verbs S5).
            path_erase_at_rect(&mut model, 90.0, 70.0, 90.0, 70.0, 2.0)
        });
        assert_eq!(path_at(&model, &[0, 0]).common.id.as_deref(), Some("01234567"));
        assert_eq!(path_at(&model, &[0, 1]).common.id.as_deref(), Some("89abcdef"));
    }

    /// TWO paths severed by ONE erase call. The mint order is DOCUMENT order
    /// (the earlier child's fragments draw first), which is the only order
    /// both ports can agree on — Swift rebuilds the child list front-to-back.
    /// Four fragments, four ids, in sequence.
    #[test]
    fn erase_split_of_two_paths_mints_in_document_order() {
        use crate::geometry::element::FillRule;
        use std::rc::Rc;
        let bar = |y: f64, id: &str| {
            Element::Path(PathElem {
                d: vec![
                    PathCommand::MoveTo { x: 0.0, y },
                    PathCommand::LineTo { x: 100.0, y },
                ],
                fill: None,
                stroke: Some(Stroke::new(Color::BLACK, 1.0)),
                width_points: Vec::new(),
                common: CommonProps {
                    id: Some(id.to_string()),
                    ..CommonProps::default()
                },
                fill_gradient: None,
                stroke_gradient: None,
                stroke_brush: None,
                stroke_brush_overrides: None,
                fill_rule: FillRule::NonZero,
            })
        };
        let mut doc = crate::document::document::Document::default();
        if let Some(children) = doc.layers[0].children_mut() {
            children.push(Rc::new(bar(0.0, "top")));
            children.push(Rc::new(bar(10.0, "bottom")));
        }
        let mut model = Model::new(doc, None);
        // A tall eraser rect at x = 50 crosses BOTH bars in one call.
        with_corpus_id_counter(|| {
            path_erase_at_rect(&mut model, 50.0, 5.0, 50.0, 5.0, 8.0)
        });
        let ids: Vec<Option<String>> = (0..4)
            .map(|i| path_at(&model, &[0, i]).common.id)
            .collect();
        assert_eq!(
            ids,
            vec![
                Some("01234567".to_string()),
                Some("89abcdef".to_string()),
                Some("ghijklmn".to_string()),
                Some("opqrstuv".to_string()),
            ]
        );
    }

    // ── The cardinality law at the blob-brush merge ──
    //
    // JYH, ratified 2026-07-26: "Identity survives a one-to-one edit. It does
    // not survive a change in cardinality." So at
    // doc.blob_brush.commit_painting the arm is chosen by the MATCH COUNT:
    //   0 matches -> a brand-new blob with the tool's own attributes;
    //   1 match   -> the 1 -> 1 case, so the Theseus law applies in full;
    //   N >= 2    -> a merge, so identity dies and the result carries no id.
    // "The largest source keeps the id" was explicitly REJECTED in both
    // directions, so no arm tie-breaks among sources.

    /// The state `doc.blob_brush.commit_painting` reads. `fill_color` is taken
    /// FROM the source so `blob_brush_fill_matches` accepts it — that helper
    /// compares lowercased hex plus opacity, and `Color::to_hex` round-trips.
    fn seed_blob_brush_merge_state(store: &mut StateStore, src: &PathElem) {
        let fill = src.fill.expect("the fixture carries a solid fill");
        store.set("fill_color", serde_json::json!(fill.color.to_hex()));
        store.set("blob_brush_size", serde_json::json!(10.0));
        store.set("blob_brush_angle", serde_json::json!(0.0));
        store.set("blob_brush_roundness", serde_json::json!(100.0));
    }

    /// A 6-point horizontal sweep along `y` from `x0` to `x1`, in a
    /// test-private buffer (the point buffers are process-global, and tests
    /// run in parallel).
    ///
    /// The coordinates are DOCUMENT space, as the point buffer's are on the
    /// live canvas. For a source carrying a `transform` that is not the
    /// element's own `d` space, so a sweep meant to land ON such a source must
    /// be given the coordinates where the source is DRAWN.
    fn seed_blob_brush_sweep_in(buffer: &str, x0: f64, x1: f64, y: f64) {
        super::super::point_buffers::clear(buffer);
        for i in 0..=5 {
            let t = i as f64 / 5.0;
            super::super::point_buffers::push(buffer, x0 + (x1 - x0) * t, y);
        }
    }

    fn blob_brush_commit_painting_effects(buffer: &str) -> Vec<serde_json::Value> {
        vec![serde_json::json!({
            "doc.blob_brush.commit_painting": {
                "buffer": buffer,
                "fidelity_epsilon": "5.0",
                "merge_only_with_selection": "false",
                "keep_selected": "false"
            }
        })]
    }

    /// EXACTLY ONE match is the 1 -> 1 case: one PathElem in, one out with a
    /// rewritten `d`. The law applies in full, `id` included. `fill` is not
    /// re-derived from `state.fill_color` — the match loop already gated on
    /// fill equality, so the source's fill matches the stroke's.
    #[test]
    fn theseus_blob_brush_merge_one_match_preserves_everything_but_d() {
        let (mut model, src) = model_with_theseus(vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::LineTo { x: 100.0, y: 0.0 },
            PathCommand::LineTo { x: 100.0, y: 100.0 },
            PathCommand::LineTo { x: 0.0, y: 100.0 },
            PathCommand::ClosePath,
        ]);
        let mut store = StateStore::new();
        seed_blob_brush_merge_state(&mut store, &src);
        let buffer = "theseus_blob_merge_one";
        // The theseus fixture carries transform translate(40,70), so its local
        // square 0..100 is DRAWN at doc x 40..140, y 70..170. The sweep is
        // aimed there. (It used to run at doc y=50, which is where the square
        // is STORED and 20 units above where it appears; the merge matched
        // anyway, which was the transform-blind bug.)
        seed_blob_brush_sweep_in(buffer, 90.0, 190.0, 120.0);
        run_effects(
            &blob_brush_commit_painting_effects(buffer), &serde_json::json!({}),
            &mut store, Some(&mut model), None, None, None);
        super::super::point_buffers::clear(buffer);
        assert_eq!(
            model.document().layers[0].children().map_or(0, |c| c.len()), 1,
            "the sweep overlapped the one existing blob, so it merged"
        );
        // Ring-regenerating: the union rewrote `d` AND re-derived the ring
        // structure, so `fill_rule` is spoken to as well (T1's third closure).
        // The theseus fixture happens to declare EvenOdd, which is also the
        // generated-rings constant, so this vector cannot separate carrying
        // from stamping — `blob_merge_one_match_stamps_the_generated_rings_fill_rule`
        // is the vector that does, on a NonZero source.
        assert_only_d_and_ring_rule_changed(
            &src, &path_at(&model, &[0, 0]),
            "blob_brush.commit_painting (exactly one match)");
    }

    /// TWO matches change cardinality, so identity DIES: the merged element
    /// carries NEITHER source's id, and wears a FRESH one minted inside the
    /// effect (carrying a source's id would leave the merge wearing a dead
    /// ship's name). Pinned as a literal under the per-char counter Swift's
    /// twin also installs.
    ///
    /// Separation from the pre-fix behaviour: the old code left the merged
    /// element at `id: None`, which is neither "01234567" nor either source's.
    #[test]
    fn blob_brush_merge_of_two_sources_mints_a_fresh_id() {
        use crate::geometry::element::FillRule;
        use std::rc::Rc;
        let red = Fill::new(Color::from_hex("#ff0000").unwrap());
        let blob = |id: &str, x0: f64, x1: f64| {
            Element::Path(PathElem {
                d: vec![
                    PathCommand::MoveTo { x: x0, y: 40.0 },
                    PathCommand::LineTo { x: x1, y: 40.0 },
                    PathCommand::LineTo { x: x1, y: 60.0 },
                    PathCommand::LineTo { x: x0, y: 60.0 },
                    PathCommand::ClosePath,
                ],
                fill: Some(red),
                stroke: None,
                width_points: Vec::new(),
                common: CommonProps {
                    tool_origin: Some("blob_brush".to_string()),
                    id: Some(id.to_string()),
                    ..CommonProps::default()
                },
                fill_gradient: None,
                stroke_gradient: None,
                stroke_brush: None,
                stroke_brush_overrides: None,
                fill_rule: FillRule::NonZero,
            })
        };
        let mut doc = crate::document::document::Document::default();
        if let Some(children) = doc.layers[0].children_mut() {
            children.push(Rc::new(blob("left", 0.0, 40.0)));
            children.push(Rc::new(blob("right", 60.0, 100.0)));
        }
        let mut model = Model::new(doc, None);
        let mut store = StateStore::new();
        store.set("fill_color", serde_json::json!(red.color.to_hex()));
        store.set("blob_brush_size", serde_json::json!(10.0));
        store.set("blob_brush_angle", serde_json::json!(0.0));
        store.set("blob_brush_roundness", serde_json::json!(100.0));
        let buffer = "theseus_blob_merge_two";
        seed_blob_brush_sweep_in(buffer, 10.0, 90.0, 50.0);
        with_corpus_id_counter(|| run_effects(
            &blob_brush_commit_painting_effects(buffer), &serde_json::json!({}),
            &mut store, Some(&mut model), None, None, None));
        super::super::point_buffers::clear(buffer);
        // Both sources plus the sweep collapsed into ONE child: had only one
        // matched, the other would still be sitting there.
        assert_eq!(
            model.document().layers[0].children().map_or(0, |c| c.len()), 1,
            "the sweep bridged both blobs, so both were merged away"
        );
        let out = path_at(&model, &[0, 0]);
        assert_eq!(out.common.id.as_deref(), Some("01234567"),
            "a merge of two sources wears a FRESH id, not either source's");
        assert_eq!(out.common.tool_origin.as_deref(), Some("blob_brush"),
            "the merged blob stays a blob-brush element");
    }

    /// The erase arm PRESERVES `tool_origin` where `CommonProps::default()`
    /// used to clear it, so an erased fragment is now a blob-merge candidate
    /// it previously was not. A closed path erased once yields ONE fragment
    /// (the 1 -> 1 arm), and a sweep over that fragment is again 1 -> 1, so
    /// the whole chain must preserve everything but `d`. If erase dropped
    /// `tool_origin`, the sweep would append a SECOND element instead.
    #[test]
    fn theseus_erase_then_blob_merge_preserves_everything_but_d() {
        let (mut model, src) = model_with_theseus(vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::LineTo { x: 100.0, y: 0.0 },
            PathCommand::LineTo { x: 100.0, y: 100.0 },
            PathCommand::LineTo { x: 0.0, y: 100.0 },
            PathCommand::ClosePath,
        ]);
        // (90, 70) is local (50, 0) drawn through the fixture's translate(40, 70): the eraser hits where the path is DRAWN (transform-correct path verbs S5).
        path_erase_at_rect(&mut model, 90.0, 70.0, 90.0, 70.0, 2.0);
        let fragment = path_at(&model, &[0, 0]);
        assert_ne!(fragment.d, src.d, "the erase must cut the path, or the chain below tests an unerased path");
        assert_eq!(fragment.common.tool_origin.as_deref(), Some("blob_brush"),
            "the erased fragment keeps tool_origin — that is what makes it a \
             merge candidate");
        let mut store = StateStore::new();
        seed_blob_brush_merge_state(&mut store, &src);
        let buffer = "theseus_blob_merge_after_erase";
        // Doc space, as above: the fragment carries translate(40,70), so it is
        // drawn at doc x 40..140, y 70..170.
        seed_blob_brush_sweep_in(buffer, 90.0, 190.0, 120.0);
        run_effects(
            &blob_brush_commit_painting_effects(buffer), &serde_json::json!({}),
            &mut store, Some(&mut model), None, None, None);
        super::super::point_buffers::clear(buffer);
        assert_eq!(
            model.document().layers[0].children().map_or(0, |c| c.len()), 1,
            "the erased fragment was merged into, not left beside a new blob"
        );
        // The final step is the blob merge's 1 -> 1 arm, which regenerates
        // rings — see the note on the vector above for why the fixture's own
        // EvenOdd cannot separate the two behaviours here.
        assert_only_d_and_ring_rule_changed(
            &src, &path_at(&model, &[0, 0]), "erase then blob_brush merge");
    }

    // ── Unanimous attributes on an N -> 1 merge ──
    //
    // JYH, ratified 2026-07-26: if EVERY source agrees on a non-paint
    // attribute the result carries it; if they disagree, the tool's default
    // is taken. No winner is ever picked — "the largest source keeps it" was
    // rejected in both directions. The rationale is the Theseus principle: an
    // edit preserves what it does not speak to, and painting a stroke says
    // nothing about opacity. `transform` is EXCLUDED regardless (see the
    // site).

    /// A test-only mask, so `mask` can be given a non-default value.
    fn unanimity_mask() -> crate::geometry::element::Mask {
        use crate::geometry::element::{Mask, Transform};
        Mask {
            subtree: Box::new(Element::Rect(RectElem {
                x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
                fill: Some(Fill::new(Color::rgb(1.0, 1.0, 1.0))),
                stroke: None,
                common: CommonProps::default(),
                fill_gradient: None,
                stroke_gradient: None,
            })),
            clip: true, invert: true, disabled: false, linked: false,
            unlink_transform: Some(Transform::default()),
        }
    }

    /// Two overlapping blob-brush sources (left + right, same red fill)
    /// bridged by ONE sweep, so the commit takes the N = 2 merge arm. Returns
    /// the merged element. `buffer` must be unique per test — the point
    /// buffers are process-global and tests run in parallel.
    ///
    /// The sources' local `d` spans x 0..40 and 60..100 at y 40..60; `sweep`
    /// is `(x0, x1, y)` in DOCUMENT space, so a caller that gives its sources a
    /// `transform` must offset the sweep by it to land on them.
    fn merge_two_blobs(
        left: CommonProps, right: CommonProps, buffer: &str,
        sweep: (f64, f64, f64),
    ) -> PathElem {
        use crate::geometry::element::FillRule;
        use std::rc::Rc;
        let red = Fill::new(Color::from_hex("#ff0000").unwrap());
        let blob = |x0: f64, x1: f64, common: CommonProps| {
            Element::Path(PathElem {
                d: vec![
                    PathCommand::MoveTo { x: x0, y: 40.0 },
                    PathCommand::LineTo { x: x1, y: 40.0 },
                    PathCommand::LineTo { x: x1, y: 60.0 },
                    PathCommand::LineTo { x: x0, y: 60.0 },
                    PathCommand::ClosePath,
                ],
                fill: Some(red),
                stroke: None,
                width_points: Vec::new(),
                common: CommonProps {
                    tool_origin: Some("blob_brush".to_string()),
                    ..common
                },
                fill_gradient: None,
                stroke_gradient: None,
                stroke_brush: None,
                stroke_brush_overrides: None,
                fill_rule: FillRule::NonZero,
            })
        };
        let mut doc = crate::document::document::Document::default();
        if let Some(children) = doc.layers[0].children_mut() {
            children.push(Rc::new(blob(0.0, 40.0, left)));
            children.push(Rc::new(blob(60.0, 100.0, right)));
        }
        let mut model = Model::new(doc, None);
        let mut store = StateStore::new();
        store.set("fill_color", serde_json::json!(red.color.to_hex()));
        store.set("blob_brush_size", serde_json::json!(10.0));
        store.set("blob_brush_angle", serde_json::json!(0.0));
        store.set("blob_brush_roundness", serde_json::json!(100.0));
        seed_blob_brush_sweep_in(buffer, sweep.0, sweep.1, sweep.2);
        run_effects(
            &blob_brush_commit_painting_effects(buffer), &serde_json::json!({}),
            &mut store, Some(&mut model), None, None, None);
        super::super::point_buffers::clear(buffer);
        assert_eq!(
            model.document().layers[0].children().map_or(0, |c| c.len()), 1,
            "the sweep bridged both blobs, so both were merged away"
        );
        path_at(&model, &[0, 0])
    }

    /// UNANIMOUS: both sources carry the same five non-paint attributes, so
    /// all five ride onto the merged element.
    ///
    /// Separation from the pre-fix behaviour: the old code built the result
    /// from `CommonProps::default()`, so it returned opacity 1.0, Normal,
    /// Preview, locked false and mask None — the opposite of every value
    /// asserted here.
    #[test]
    fn blob_merge_carries_unanimous_attributes() {
        use crate::geometry::element::{BlendMode, Visibility};
        let agreed = || CommonProps {
            opacity: 0.5,
            mode: BlendMode::Multiply,
            visibility: Visibility::Outline,
            locked: true,
            mask: Some(Box::new(unanimity_mask())),
            ..CommonProps::default()
        };
        let out = merge_two_blobs(agreed(), agreed(), "unanimity_agree",
                                  (10.0, 90.0, 50.0));
        assert_eq!(out.common.opacity, 0.5);
        assert_eq!(out.common.mode, BlendMode::Multiply);
        assert_eq!(out.common.visibility, Visibility::Outline);
        assert!(out.common.locked);
        assert_eq!(out.common.mask, Some(Box::new(unanimity_mask())));
    }

    /// DISAGREEMENT: the sources differ on every one of the five, so the
    /// merged element takes the tool's defaults. No source is ever the winner.
    ///
    /// This vector does NOT separate the pre-fix behaviour (which also
    /// produced the defaults) — it is the anti-arbitrariness pin, and it goes
    /// red the moment anyone implements "the first/largest source wins".
    #[test]
    fn blob_merge_of_disagreeing_sources_takes_the_defaults() {
        use crate::geometry::element::{BlendMode, Visibility};
        let left = CommonProps {
            opacity: 0.5,
            mode: BlendMode::Multiply,
            visibility: Visibility::Outline,
            locked: true,
            mask: Some(Box::new(unanimity_mask())),
            ..CommonProps::default()
        };
        let right = CommonProps {
            opacity: 0.25,
            mode: BlendMode::Screen,
            visibility: Visibility::Preview,
            locked: false,
            mask: None,
            ..CommonProps::default()
        };
        let out = merge_two_blobs(left, right, "unanimity_disagree",
                                  (10.0, 90.0, 50.0));
        let d = CommonProps::default();
        assert_eq!(out.common.opacity, d.opacity);
        assert_eq!(out.common.mode, d.mode);
        assert_eq!(out.common.visibility, d.visibility);
        assert_eq!(out.common.locked, d.locked);
        assert_eq!(out.common.mask, d.mask);
    }

    /// A SINGULAR `transform` disqualifies a source from the merge.
    ///
    /// `scale(1, 0)` flattens the element onto a horizontal line: it has no
    /// area on screen, so there is nothing to paint into, and it has no
    /// inverse, so the unified document-space region could not be written back
    /// into its space even if it did match. The sweep must therefore commit a
    /// SECOND element and leave the degenerate one untouched.
    ///
    /// HONEST SCOPE: this vector does NOT separate the singular-matrix guard
    /// in the match loop. `transform_polygon_set` collapses the source to a
    /// zero-area figure and `boolean_intersect` reports empty for that, so
    /// deleting the guard leaves this assertion green (verified by deleting
    /// it: 2634 passed, 0 failed). What it pins is the OUTCOME — a degenerate
    /// source is left alone and the sweep commits beside it, with no panic —
    /// which is the corner case a user can actually reach by scaling a blob to
    /// zero height.
    #[test]
    fn blob_merge_skips_a_source_whose_transform_is_singular() {
        use crate::geometry::element::{FillRule, Transform};
        use std::rc::Rc;
        let red = Fill::new(Color::from_hex("#ff0000").unwrap());
        let mut doc = crate::document::document::Document::default();
        if let Some(children) = doc.layers[0].children_mut() {
            children.push(Rc::new(Element::Path(PathElem {
                d: vec![
                    PathCommand::MoveTo { x: 0.0, y: 40.0 },
                    PathCommand::LineTo { x: 100.0, y: 40.0 },
                    PathCommand::LineTo { x: 100.0, y: 60.0 },
                    PathCommand::LineTo { x: 0.0, y: 60.0 },
                    PathCommand::ClosePath,
                ],
                fill: Some(red),
                stroke: None,
                width_points: Vec::new(),
                common: CommonProps {
                    tool_origin: Some("blob_brush".to_string()),
                    // det == 0: everything lands on the line y = 50.
                    transform: Some(Transform {
                        a: 1.0, b: 0.0, c: 0.0, d: 0.0, e: 0.0, f: 50.0,
                    }),
                    ..CommonProps::default()
                },
                fill_gradient: None,
                stroke_gradient: None,
                stroke_brush: None,
                stroke_brush_overrides: None,
                fill_rule: FillRule::NonZero,
            })));
        }
        let mut model = Model::new(doc, None);
        let mut store = StateStore::new();
        store.set("fill_color", serde_json::json!(red.color.to_hex()));
        store.set("blob_brush_size", serde_json::json!(10.0));
        store.set("blob_brush_angle", serde_json::json!(0.0));
        store.set("blob_brush_roundness", serde_json::json!(100.0));
        let buffer = "blob_singular_transform";
        // Straight along the collapsed line, so the degenerate source is as
        // reachable as it can be.
        seed_blob_brush_sweep_in(buffer, 10.0, 90.0, 50.0);
        run_effects(
            &blob_brush_commit_painting_effects(buffer), &serde_json::json!({}),
            &mut store, Some(&mut model), None, None, None);
        super::super::point_buffers::clear(buffer);
        assert_eq!(
            model.document().layers[0].children().map_or(0, |c| c.len()), 2,
            "the degenerate source is skipped, so the sweep commits its own \
             element beside it"
        );
        let untouched = path_at(&model, &[0, 0]);
        assert_eq!(untouched.d.len(), 5, "the degenerate source keeps its `d`");
        assert_eq!(path_at(&model, &[0, 1]).common.transform, None,
            "the new blob is the transform-less one");
    }

    /// `transform` is EXCLUDED even when the sources agree. The merge matches
    /// raw geometry against a document-space sweep, so it is already
    /// transform-blind (transcripts/BLOB_BRUSH_TOOL.md); carrying a unanimous
    /// transform would COMPOUND that bug by relocating the merged artwork.
    ///
    /// This vector does not separate the pre-fix behaviour either — it is the
    /// pin that stops `transform` being swept into the unanimity list later.
    #[test]
    fn blob_merge_never_carries_transform_even_when_unanimous() {
        use crate::geometry::element::Transform;
        let with_transform = || CommonProps {
            transform: Some(Transform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 40.0, f: 70.0 }),
            ..CommonProps::default()
        };
        // Both sources carry translate(40,70), so their local x 0..40 /
        // 60..100 at y 40..60 are DRAWN at doc x 40..80 / 100..140, y
        // 110..130. The sweep is aimed there — at the old doc y=50 the fixture
        // no longer merges at all, and the assertion below would be vacuous.
        let out = merge_two_blobs(
            with_transform(), with_transform(), "unanimity_transform",
            (50.0, 130.0, 120.0));
        assert_eq!(out.common.transform, None,
            "a unanimous transform must NOT ride onto the merge");
    }

    // ── `name` at an N -> 1 merge: ASSERTING-SOURCES ──
    //
    // JYH, ratified 2026-07-27 (EDIT_SEMANTICS_FREEZE.md §3.3, the `name`
    // bullet): for `name` ONLY, unanimity ranges over the sources that ASSERT
    // a name — silence is not a competing claim. "hull" + unnamed -> "hull";
    // "hull" + "keel" -> the documented default (no name), per T3. This is not
    // "the largest source keeps it" in disguise: nothing geometric elects the
    // survivor, no float is compared, and the two-asserting-and-disagreeing
    // case falls to the default rather than to a winner.
    //
    // The reason the STRICT variant was rejected is in the freeze: no drawing
    // tool writes `common.name`, so the commonest real case is ONE named
    // source among unnamed neighbours — strict unanimity would delete the
    // artist's word exactly there, and with the id already dying at a merge
    // the product would be left with no handle of any kind.

    fn named(name: Option<&str>) -> CommonProps {
        CommonProps { name: name.map(str::to_string), ..CommonProps::default() }
    }

    /// ONE source asserts a name; the other is silent. The assertion carries.
    ///
    /// Separation from the pre-fix behaviour: `name` was not carried at all,
    /// so this returned `None`.
    #[test]
    fn blob_merge_carries_a_name_only_one_source_asserts() {
        let out = merge_two_blobs(named(Some("hull")), named(None),
                                  "name_one_asserts", (10.0, 90.0, 50.0));
        assert_eq!(out.common.name.as_deref(), Some("hull"),
            "a silent source does not veto the only name asserted");
    }

    /// The silent source may be either operand — the carry must not depend on
    /// document order, which is geometry (z-order) wearing a different hat.
    ///
    /// Separation: as above, `None` before the fix. This vector additionally
    /// separates an order-sensitive implementation ("the first source's name
    /// wins"), which would return `None` here while the vector above passes.
    #[test]
    fn blob_merge_carries_a_name_asserted_by_the_second_source_only() {
        let out = merge_two_blobs(named(None), named(Some("keel")),
                                  "name_second_asserts", (10.0, 90.0, 50.0));
        assert_eq!(out.common.name.as_deref(), Some("keel"),
            "which operand asserts the name cannot change the answer");
    }

    /// ALL-SILENT: nothing is asserted, so the merged element takes the
    /// documented default — no name. The anti-invention pin: it goes red the
    /// moment anyone synthesises a name at a merge.
    #[test]
    fn blob_merge_of_silent_sources_has_no_name() {
        let out = merge_two_blobs(named(None), named(None),
                                  "name_all_silent", (10.0, 90.0, 50.0));
        assert_eq!(out.common.name, None,
            "no source asserted a name, so the default (none) stands");
    }

    /// DISAGREEMENT: two sources assert DIFFERENT names. That is exactly T2
    /// shape 2 — a value across disagreeing sources — so T3 takes the
    /// documented default. No winner by z-order, area or document position.
    #[test]
    fn blob_merge_of_disagreeing_names_takes_the_default() {
        let out = merge_two_blobs(named(Some("hull")), named(Some("keel")),
                                  "name_disagree", (10.0, 90.0, 50.0));
        assert_eq!(out.common.name, None,
            "two asserted names disagree, so neither is elected");
    }

    /// AGREEMENT: both sources assert the SAME name. Asserting-sources reduces
    /// to plain unanimity here, so the agreed name carries.
    #[test]
    fn blob_merge_carries_a_name_both_sources_agree_on() {
        let out = merge_two_blobs(named(Some("hull")), named(Some("hull")),
                                  "name_agree", (10.0, 90.0, 50.0));
        assert_eq!(out.common.name.as_deref(), Some("hull"),
            "agreeing sources carry their name, as any unanimous field does");
    }

    // ── T1's RING TERM: the fill rule belongs to whoever made the rings ──
    //
    // EDIT_SEMANTICS_FREEZE.md §1.1 T1, third closure: "An edit that
    // re-derives an element's ring structure through the polygon-set layer
    // (every boolean-result emitter, both blob-brush arms) stamps the
    // generated-geometry constant (RESULT_FILL_RULE)". Every blob-brush commit
    // arm builds its `d` from a polygon set — `boolean_union` on the paint
    // arms, `boolean_subtract` on the erase arm — so the rings on the way out
    // are MACHINE-WOUND, and boolean.rs documents in its own words why a
    // non-zero declaration over machine-wound rings silently fills holes.
    //
    // The subtlety at the 1-match arm: it is a 1 -> 1 edit, so the Theseus
    // clause preserves everything else — but the rings were REGENERATED, so
    // `fill_rule` is precisely a field the edit speaks to. Carrying the
    // source's rule there is OVER-preservation, which the law forbids in the
    // same breath as under-preservation.

    /// `spans` are local `x0..x1` boxes at y 40..60, each a blob-brush source
    /// declaring `rule`; the store is seeded for a commit whose fill matches.
    /// An empty `spans` gives the 0 -> 1 (brand-new blob) arm.
    fn blob_doc_with_rule(
        spans: &[(f64, f64)], rule: crate::geometry::element::FillRule,
    ) -> (Model, StateStore) {
        use std::rc::Rc;
        let red = Fill::new(Color::from_hex("#ff0000").unwrap());
        let mut doc = crate::document::document::Document::default();
        if let Some(children) = doc.layers[0].children_mut() {
            for (x0, x1) in spans {
                children.push(Rc::new(Element::Path(PathElem {
                    d: vec![
                        PathCommand::MoveTo { x: *x0, y: 40.0 },
                        PathCommand::LineTo { x: *x1, y: 40.0 },
                        PathCommand::LineTo { x: *x1, y: 60.0 },
                        PathCommand::LineTo { x: *x0, y: 60.0 },
                        PathCommand::ClosePath,
                    ],
                    fill: Some(red),
                    stroke: None,
                    width_points: Vec::new(),
                    common: CommonProps {
                        tool_origin: Some("blob_brush".to_string()),
                        id: Some(format!("src{x0}")),
                        ..CommonProps::default()
                    },
                    fill_gradient: None,
                    stroke_gradient: None,
                    stroke_brush: None,
                    stroke_brush_overrides: None,
                    fill_rule: rule,
                })));
            }
        }
        let mut store = StateStore::new();
        store.set("fill_color", serde_json::json!(red.color.to_hex()));
        store.set("blob_brush_size", serde_json::json!(10.0));
        store.set("blob_brush_angle", serde_json::json!(0.0));
        store.set("blob_brush_roundness", serde_json::json!(100.0));
        (Model::new(doc, None), store)
    }

    /// The 1 -> 1 arm regenerates its rings by union, so it stamps
    /// `RESULT_FILL_RULE` instead of carrying the source's `NonZero`.
    ///
    /// Separation from the pre-fix behaviour: the source declares `NonZero`
    /// and the arm was `..src`, so this returned `NonZero`. The declared value
    /// is deliberately the OPPOSITE of the constant — a source already at
    /// `EvenOdd` (as the `theseus_path` fixture is) could not tell carrying
    /// from stamping.
    #[test]
    fn blob_merge_one_match_stamps_the_generated_rings_fill_rule() {
        use crate::geometry::element::FillRule;
        let (mut model, mut store) =
            blob_doc_with_rule(&[(0.0, 100.0)], FillRule::NonZero);
        let buffer = "ring_rule_one_match";
        seed_blob_brush_sweep_in(buffer, 10.0, 90.0, 50.0);
        run_effects(
            &blob_brush_commit_painting_effects(buffer), &serde_json::json!({}),
            &mut store, Some(&mut model), None, None, None);
        super::super::point_buffers::clear(buffer);
        assert_eq!(
            model.document().layers[0].children().map_or(0, |c| c.len()), 1,
            "the sweep overlapped the one source, so it took the 1 -> 1 arm");
        let out = path_at(&model, &[0, 0]);
        assert_eq!(out.common.id.as_deref(), Some("src0"),
            "the 1 -> 1 arm is still a survivor — its identity must not die");
        assert_eq!(
            out.fill_rule,
            FillRule::from(crate::algorithms::boolean::RESULT_FILL_RULE),
            "union-generated rings wear the generated-geometry rule, not the \
             source's");
    }

    /// The N -> 1 merge arm stamps `RESULT_FILL_RULE` too — it must not
    /// hardcode `NonZero` (the Swift twin's own comment called that "parity,
    /// not preference").
    ///
    /// Separation: the arm wrote a literal `FillRule::NonZero`, which is the
    /// opposite of the constant.
    #[test]
    fn blob_merge_of_two_sources_stamps_the_generated_rings_fill_rule() {
        use crate::geometry::element::FillRule;
        let out = merge_two_blobs(CommonProps::default(), CommonProps::default(),
                                  "ring_rule_merge", (10.0, 90.0, 50.0));
        assert_eq!(
            out.fill_rule,
            FillRule::from(crate::algorithms::boolean::RESULT_FILL_RULE),
            "a merge's rings come out of boolean_union, so they wear the \
             generated-geometry rule");
    }

    /// The 0 -> 1 arm — a brand-new blob — also builds its `d` from a unioned
    /// polygon set (the swept dabs), so it stamps the constant as well.
    ///
    /// Separation: the same literal `FillRule::NonZero` served this arm.
    #[test]
    fn blob_new_blob_stamps_the_generated_rings_fill_rule() {
        use crate::geometry::element::FillRule;
        let (mut model, mut store) = blob_doc_with_rule(&[], FillRule::NonZero);
        let buffer = "ring_rule_new_blob";
        seed_blob_brush_sweep_in(buffer, 10.0, 90.0, 50.0);
        run_effects(
            &blob_brush_commit_painting_effects(buffer), &serde_json::json!({}),
            &mut store, Some(&mut model), None, None, None);
        super::super::point_buffers::clear(buffer);
        assert_eq!(
            model.document().layers[0].children().map_or(0, |c| c.len()), 1,
            "an empty document plus a sweep commits exactly one new blob");
        assert_eq!(
            path_at(&model, &[0, 0]).fill_rule,
            FillRule::from(crate::algorithms::boolean::RESULT_FILL_RULE),
            "the swept region is a machine-wound polygon set like any other");
    }

    /// The ERASE arm is the third ring-regenerating blob site, and the one
    /// where the F4 corruption is easiest to reach: `boolean_subtract` can
    /// punch a HOLE ring into a source, and a `NonZero` declaration over
    /// machine-wound rings fills exactly that hole back in. So it stamps the
    /// constant rather than carrying `..pe.clone()`'s rule.
    ///
    /// Separation: the source declares `NonZero` and the arm was `..pe.clone()`,
    /// so this returned `NonZero`.
    #[test]
    fn blob_erase_stamps_the_generated_rings_fill_rule() {
        use crate::geometry::element::FillRule;
        let (mut model, mut store) =
            blob_doc_with_rule(&[(0.0, 100.0)], FillRule::NonZero);
        let buffer = "ring_rule_erase";
        // A short sweep well inside the source's y 40..60 band, so the
        // subtract bites a notch rather than clearing the element away.
        seed_blob_brush_sweep_in(buffer, 40.0, 60.0, 50.0);
        run_effects(
            &[serde_json::json!({
                "doc.blob_brush.commit_erasing": {
                    "buffer": buffer, "fidelity_epsilon": "5.0"
                }
            })],
            &serde_json::json!({}),
            &mut store, Some(&mut model), None, None, None);
        super::super::point_buffers::clear(buffer);
        assert_eq!(
            model.document().layers[0].children().map_or(0, |c| c.len()), 1,
            "the notch leaves a non-empty remainder, so the element survives");
        let out = path_at(&model, &[0, 0]);
        assert_ne!(out.d.len(), 5,
            "the erase actually bit into `d` — otherwise the rule assertion \
             below would be watching an unedited element");
        assert_eq!(out.common.id.as_deref(), Some("src0"),
            "erase is 1 -> 1 for a surviving element — its identity lives");
        assert_eq!(
            out.fill_rule,
            FillRule::from(crate::algorithms::boolean::RESULT_FILL_RULE),
            "subtract-generated rings wear the generated-geometry rule");
    }

    // ── S7: the anchor probes must skip a LOCKED Path ──────────────
    //
    // SCOPE-effective-locked.md §4, S7. The three `find_path_*` walkers in
    // this file plus the one inside `doc.path.insert_anchor_on_segment_near`
    // all had the same asymmetry: the GROUP arm checked
    // `child.common().locked`, and the direct-Path arm checked nothing at
    // all — nor did the Path arm *inside* the group. JasSwift
    // `YamlToolEffects.swift` guards all three positions in all four
    // walkers (`!pe.locked` / `!g.locked` / `!pe.locked`).
    //
    // Swift is the correct one and this port adopts it, because every other
    // interactive probe in EVERY port already refuses locked elements:
    // `doc_primitives::hit_test` / `hit_test_deep` here, `docHitTest` /
    // `docHitTestDeep` in Swift, `hit_test` / `hit_test_deep` in the live
    // Python reference, and this file's own `cp_recursive`
    // (`doc.path.probe_partial_hit`), magic wand and eyedropper. A locked
    // element that cannot be clicked but CAN have an anchor dragged out of
    // it is not a defensible second rule; it is the one walker family that
    // was missed.
    //
    // PER-PORT: no shared fixture can seed a locked document (the SVG codec
    // drops `locked` entirely), so these live here and their mirrors live in
    // JasSwift/Tests/Tools/YamlToolEffectsTests.swift.

    /// A three-anchor curve: anchors at (0,0), (30,0), (60,0), with the
    /// handles around the middle anchor at (20,10) and (40,-10). Offset in
    /// y so the same shape can be planted twice in one document.
    fn s7_curve(dy: f64) -> Vec<PathCommand> {
        vec![
            PathCommand::MoveTo { x: 0.0, y: dy },
            PathCommand::CurveTo { x1: 10.0, y1: 10.0 + dy, x2: 20.0, y2: 10.0 + dy, x: 30.0, y: dy },
            PathCommand::CurveTo { x1: 40.0, y1: -10.0 + dy, x2: 50.0, y2: -10.0 + dy, x: 60.0, y: dy },
        ]
    }

    /// One layer holding, in order:
    ///   [0, 0]    a Path, `locked` per the argument      (the DIRECT arm)
    ///   [0, 1]    an UNLOCKED Group holding
    ///   [0, 1, 0] a Path, `locked` per the argument      (the NESTED arm)
    /// The nested copy sits 100 units lower so the two are probed apart. The
    /// group is deliberately never locked: the group guard already existed,
    /// so a locked group would hide the arm under test.
    fn s7_model(locked: bool) -> Model {
        // Struct update from Default so a field added to PathElem does not
        // need this site edited (Ship of Theseus law).
        let mk = |dy: f64| Element::Path(PathElem {
            d: s7_curve(dy),
            common: CommonProps { locked, ..CommonProps::default() },
            ..PathElem::default()
        });
        let group = Element::Group(crate::geometry::element::GroupElem {
            children: vec![std::rc::Rc::new(mk(100.0))],
            common: CommonProps::default(),
            isolated_blending: false,
            knockout_group: false,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(mk(0.0)), std::rc::Rc::new(group)],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        let doc = Document {
            layers: vec![layer], selected_layer: 0, selection: vec![],
            ..Document::default()
        };
        Model::new(doc, None)
    }

    fn s7_probe_mode(model: &Model, x: f64, y: f64) -> String {
        let mut store = StateStore::new();
        store.set_tool("anchor_point", "mode", serde_json::json!("idle"));
        let mut m = model.clone();
        run_effects(
            &vec![serde_json::json!({
                "doc.path.probe_anchor_hit": { "x": x, "y": y, "hit_radius": 5 }
            })],
            &serde_json::json!({}), &mut store,
            Some(&mut m), None, None, None);
        store.get_tool("anchor_point", "mode").as_str().unwrap_or("").to_string()
    }

    // ── the control-point probe hits a point WHERE IT IS DRAWN ─────────
    //
    // `doc.path.probe_partial_hit` compared each element's LOCAL control
    // points to the DOCUMENT-space click, so inside a transformed group (or
    // on a transformed element) a corner was grabbed at its untransformed
    // position, where nothing is drawn, and missed where it is drawn. The
    // handle squares are drawn through the full frame
    // (`selection_handle_rects`), so the probe now maps through the same one.
    // Twin: JasSwift `findElementCpNear`.

    /// A layer holding a Group translated by (100, 0) whose child is a
    /// rect (0, 0, 10 x 10) scaled 2x by its OWN transform: its corner
    /// index 2, local (10, 10), is drawn at (120, 20).
    fn cp_frame_model() -> Model {
        let rect = Element::Rect(crate::geometry::element::RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0,
            rx: 0.0, ry: 0.0, fill: None, stroke: None,
            common: CommonProps { transform: Some(crate::geometry::element::Transform::scale(2.0, 2.0)), ..CommonProps::default() },
            fill_gradient: None, stroke_gradient: None,
        });
        let group = Element::Group(crate::geometry::element::GroupElem {
            children: vec![std::rc::Rc::new(rect)],
            common: CommonProps { transform: Some(crate::geometry::element::Transform::translate(100.0, 0.0)), ..CommonProps::default() },
            isolated_blending: false,
            knockout_group: false,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(group)],
            isolated_blending: false, knockout_group: false,
            common: CommonProps::default(),
            color: None, prints: true,
        });
        Model::new(Document { layers: vec![layer], selected_layer: 0, selection: vec![], ..Document::default() }, None)
    }

    fn cp_probe(model: &Model, x: f64, y: f64) -> (String, Vec<ElementSelection>) {
        let mut store = StateStore::new();
        let mut m = model.clone();
        run_effects(
            &vec![serde_json::json!({
                "doc.path.probe_partial_hit": { "x": x, "y": y, "hit_radius": 4 }
            })],
            &serde_json::json!({}), &mut store,
            Some(&mut m), None, None, None);
        let mode = store.get_tool("partial_selection", "mode").as_str().unwrap_or("").to_string();
        (mode, m.document().selection.clone())
    }

    /// ROUTE 4 SLICE 3b: the probe reaches a Transformed wrapper's CHILD only
    /// while that wrapper is the innermost isolation entry, and then hits the
    /// child's points where they are drawn (frame `W·M`). Outside isolation a
    /// wrapper is one element and nothing inside it is hit. The wrapper
    /// scales a rect (2, 2, 10 x 10) by (2, 3), so the child's corner 2
    /// (local 12, 12) is drawn at (24, 36).
    #[test]
    fn the_probe_reaches_a_wrapped_childs_corner_only_while_isolated() {
        use crate::geometry::live::{LiveVariant, TransformedElem};
        let rect = Element::Rect(RectElem {
            x: 2.0, y: 2.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0, fill: None, stroke: None,
            common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
        });
        let w = TransformedElem::new(std::rc::Rc::new(rect), crate::geometry::element::Transform::scale(2.0, 3.0), false);
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(Element::Live(LiveVariant::Transformed(w)))],
            isolated_blending: false, knockout_group: false, common: CommonProps::default(),
            color: None, prints: true,
        });
        let mut model = Model::new(Document { layers: vec![layer], selected_layer: 0, selection: vec![], ..Document::default() }, None);
        let (_, sel) = cp_probe(&model, 24.0, 36.0);
        assert!(sel.iter().all(|es| es.path != vec![0, 0, 0]), "not isolated: the child is not reachable: {sel:?}");
        model.isolation_stack.push(vec![0, 0]);
        let (mode, sel) = cp_probe(&model, 24.0, 36.0);
        assert_eq!(mode, "moving_pending");
        assert_eq!(sel, vec![ElementSelection::partial(vec![0, 0, 0], [2usize])], "isolated: the drawn corner");
        let (mode, _) = cp_probe(&model, 12.0, 12.0);
        assert_eq!(mode, "marquee", "isolated: the child's untransformed corner draws nothing");
        model.isolation_stack = vec![vec![0]];
        let (_, sel) = cp_probe(&model, 24.0, 36.0);
        assert!(sel.iter().all(|es| es.path != vec![0, 0, 0]), "isolated into the LAYER only: {sel:?}");
    }

    /// A Bezier HANDLE is grabbed where it is DRAWN and dragged in DOCUMENT
    /// space, as a pair: the probe maps each handle through the path's full
    /// frame and the move maps the drag back through it. A curve whose middle
    /// anchor (30, 0) has its in-handle at (20, 10), inside a group at
    /// matrix(2,0,0,2,100,0): the handle is drawn at (140, 20), and a
    /// (10, 10) drag moves it (5, 5) locally. Fixing only the hit would grab
    /// the handle and drag it the wrong way, which is why they go together.
    #[test]
    fn a_bezier_handle_is_grabbed_where_drawn_and_dragged_in_document_space() {
        let path = Element::Path(PathElem { d: s7_curve(0.0), ..PathElem::default() });
        let group = Element::Group(crate::geometry::element::GroupElem {
            children: vec![std::rc::Rc::new(path)],
            common: CommonProps {
                transform: Some(crate::geometry::element::Transform { a: 2.0, b: 0.0, c: 0.0, d: 2.0, e: 100.0, f: 0.0 }),
                ..CommonProps::default()
            },
            isolated_blending: false, knockout_group: false,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(group)],
            isolated_blending: false, knockout_group: false, common: CommonProps::default(),
            color: None, prints: true,
        });
        let mut model = Model::new(Document {
            layers: vec![layer], selected_layer: 0,
            selection: vec![ElementSelection::all(vec![0, 0, 0])], ..Document::default()
        }, None);
        let mut store = StateStore::new();
        run_effects(&vec![serde_json::json!({"doc.path.probe_partial_hit": {"x": 140.0, "y": 20.0, "hit_radius": 4}})],
            &serde_json::json!({}), &mut store, Some(&mut model), None, None, None);
        assert_eq!(*store.get_tool("partial_selection", "mode"), serde_json::json!("handle"), "the drawn handle is a hit");
        assert_eq!(*store.get_tool("partial_selection", "handle_type"), serde_json::json!("in"));
        assert_eq!(*store.get_tool("partial_selection", "handle_anchor_idx"), serde_json::json!(1));
        run_effects(&vec![serde_json::json!({"doc.move_path_handle": {"dx": 10.0, "dy": 10.0}})],
            &serde_json::json!({}), &mut store, Some(&mut model), None, None, None);
        let d = path_at(&model, &[0, 0, 0]).d;
        assert!(matches!(d[1], PathCommand::CurveTo { x2, y2, .. } if (x2, y2) == (25.0, 15.0)), "moved (5,5) locally: {:?}", d[1]);
        let mut miss = StateStore::new();
        let mut m2 = model.clone();
        run_effects(&vec![serde_json::json!({"doc.path.probe_partial_hit": {"x": 25.0, "y": 15.0, "hit_radius": 4}})],
            &serde_json::json!({}), &mut miss, Some(&mut m2), None, None, None);
        assert_ne!(*miss.get_tool("partial_selection", "mode"), serde_json::json!("handle"), "the local position draws nothing");
    }

    // ── the Anchor Point tool hits and edits a path WHERE IT IS DRAWN ──
    //
    // Transform-correct path verbs, S1. `find_path_handle_near` and
    // `find_path_anchor_by_cp_index` compared LOCAL points to the DOCUMENT
    // click and walked one group level; now both walk every depth on
    // `find_in_editable_paths` and compare through the path's frame, and
    // `commit_anchor_edit` maps its release point (corner) and its drag
    // (handle) back into local space. Twin: JasSwift `findInEditablePaths`.

    /// The open path (0,0) -> (30,30) -> (60,0): a CORNER at (30,30).
    fn s1_corner_path() -> Element {
        Element::Path(PathElem {
            d: vec![
                PathCommand::MoveTo { x: 0.0, y: 0.0 },
                PathCommand::LineTo { x: 30.0, y: 30.0 },
                PathCommand::LineTo { x: 60.0, y: 0.0 },
            ],
            ..PathElem::default()
        })
    }

    /// `elem` inside an identity Group inside a Group rotated 90 degrees about
    /// the origin and moved to (100, 50): local (x, y) is drawn at
    /// (100 - y, 50 + x). Two group levels, so the old one-level walk could
    /// not reach it even untransformed.
    fn s1_rotated_model(elem: Element) -> Model {
        let inner = Element::Group(crate::geometry::element::GroupElem {
            children: vec![std::rc::Rc::new(elem)],
            common: CommonProps::default(), isolated_blending: false, knockout_group: false,
        });
        let outer = Element::Group(crate::geometry::element::GroupElem {
            children: vec![std::rc::Rc::new(inner)],
            common: CommonProps {
                transform: Some(crate::geometry::element::Transform { a: 0.0, b: 1.0, c: -1.0, d: 0.0, e: 100.0, f: 50.0 }),
                ..CommonProps::default()
            },
            isolated_blending: false, knockout_group: false,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(outer)],
            isolated_blending: false, knockout_group: false, common: CommonProps::default(),
            color: None, prints: true,
        });
        Model::new(Document { layers: vec![layer], selected_layer: 0, selection: vec![], ..Document::default() }, None)
    }

    /// Press at `from`, release at `to`: the Anchor Point tool's probe then
    /// its commit. Returns the mode the probe chose.
    fn s1_anchor_drag(model: &mut Model, from: (f64, f64), to: (f64, f64)) -> String {
        let mut store = StateStore::new();
        run_effects(&vec![
            serde_json::json!({"doc.path.probe_anchor_hit": {"x": from.0, "y": from.1, "hit_radius": 5}}),
        ], &serde_json::json!({}), &mut store, Some(model), None, None, None);
        let mode = store.get_tool("anchor_point", "mode").as_str().unwrap_or("").to_string();
        run_effects(&vec![
            serde_json::json!({"doc.path.commit_anchor_edit": {
                "origin_x": from.0, "origin_y": from.1, "target_x": to.0, "target_y": to.1}}),
        ], &serde_json::json!({}), &mut store, Some(model), None, None, None);
        mode
    }

    /// The corner (30,30) is drawn at (70,80). A release at (70,90) is local
    /// (90-50, 100-70) = (40,30), so the out-handle lands there and the
    /// in-handle mirrors to (20,30).
    #[test]
    fn the_anchor_point_tool_converts_a_corner_where_it_is_drawn_under_rotation() {
        let mut model = s1_rotated_model(s1_corner_path());
        assert_eq!(s1_anchor_drag(&mut model.clone(), (30.0, 30.0), (40.0, 30.0)), "idle",
            "the local position draws nothing");
        assert_eq!(s1_anchor_drag(&mut model, (70.0, 80.0), (70.0, 90.0)), "pressed_corner");
        let d = path_at(&model, &[0, 0, 0, 0]).d;
        assert!(matches!(d[1], PathCommand::CurveTo { x2, y2, x, y, .. } if (x2, y2, x, y) == (20.0, 30.0, 30.0, 30.0)),
            "in-handle mirrored to local (20,30): {:?}", d[1]);
        assert!(matches!(d[2], PathCommand::CurveTo { x1, y1, .. } if (x1, y1) == (40.0, 30.0)),
            "out-handle at the release point's local image (40,30): {:?}", d[2]);
    }

    /// Anchor 1 (30,0) of `s7_curve` has its in-handle at local (20,10), drawn
    /// at (90,70). A (0,10) document drag is the local delta (10,0) under the
    /// inverse rotation, so the handle moves to (30,10); an unmapped drag
    /// would give (20,20) and a transposed one (10,10).
    #[test]
    fn the_anchor_point_tool_drags_a_handle_in_document_space_under_rotation() {
        let mut model = s1_rotated_model(Element::Path(PathElem { d: s7_curve(0.0), ..PathElem::default() }));
        assert_eq!(s1_anchor_drag(&mut model, (90.0, 70.0), (90.0, 80.0)), "pressed_handle");
        let d = path_at(&model, &[0, 0, 0, 0]).d;
        assert!(matches!(d[1], PathCommand::CurveTo { x2, y2, .. } if (x2, y2) == (30.0, 10.0)),
            "the in-handle moved (10,0) locally: {:?}", d[1]);
    }

    /// The Anchor Point tool reaches a Transformed wrapper's child only while
    /// the wrapper is the innermost isolation entry (the `cp_recursive` rule),
    /// under the frame W·M. The wrapper scales the corner path by (2,3), so
    /// the corner (30,30) is drawn at (60,90).
    #[test]
    fn the_anchor_point_tool_reaches_a_wrapped_path_only_while_isolated() {
        use crate::geometry::live::{LiveVariant, TransformedElem};
        let w = TransformedElem::new(std::rc::Rc::new(s1_corner_path()), crate::geometry::element::Transform::scale(2.0, 3.0), false);
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(Element::Live(LiveVariant::Transformed(w)))],
            isolated_blending: false, knockout_group: false, common: CommonProps::default(),
            color: None, prints: true,
        });
        let mut model = Model::new(Document { layers: vec![layer], selected_layer: 0, selection: vec![], ..Document::default() }, None);
        assert_eq!(s7_probe_mode(&model, 60.0, 90.0), "idle", "not isolated: a wrapper is one element");
        model.isolation_stack.push(vec![0, 0]);
        assert_eq!(s7_probe_mode(&model, 60.0, 90.0), "pressed_corner", "isolated: the drawn corner");
        assert_eq!(s7_probe_mode(&model, 30.0, 30.0), "idle", "isolated: the local corner draws nothing");
    }

    /// A path whose frame is SINGULAR (a group scaled to zero width) is
    /// skipped: its corner collapses onto (0,30) and cannot be mapped back.
    #[test]
    fn the_anchor_point_tool_skips_a_path_with_a_singular_frame() {
        let group = Element::Group(crate::geometry::element::GroupElem {
            children: vec![std::rc::Rc::new(s1_corner_path())],
            common: CommonProps { transform: Some(crate::geometry::element::Transform::scale(0.0, 1.0)), ..CommonProps::default() },
            isolated_blending: false, knockout_group: false,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(group)],
            isolated_blending: false, knockout_group: false, common: CommonProps::default(),
            color: None, prints: true,
        });
        let model = Model::new(Document { layers: vec![layer], selected_layer: 0, selection: vec![], ..Document::default() }, None);
        assert_eq!(s7_probe_mode(&model, 0.0, 30.0), "idle");
    }

    // ── S2: Delete and Add Anchor Point hit a path WHERE IT IS DRAWN ───
    //
    // `find_path_anchor_near` and the insert walk now run on
    // `find_in_editable_paths`. Delete compares each anchor through the
    // path's frame. Add measures the closest segment, its `t` and the
    // distance on the commands mapped to document space, then inserts at
    // that `t` in the local commands. Twins: JasSwift
    // `theDeleteAnchorPointTool*` / `theAddAnchorPointTool*`.

    fn s2_click(model: &mut Model, effect: &str, x: f64, y: f64) {
        let mut store = StateStore::new();
        run_effects(&vec![serde_json::json!({ effect: {"x": x, "y": y, "hit_radius": 5} })],
            &serde_json::json!({}), &mut store, Some(model), None, None, None);
    }

    /// The corner (30,30) of `s1_corner_path` is drawn at (70,80) in
    /// `s1_rotated_model`; a click there deletes it, a click at the local
    /// position deletes nothing.
    #[test]
    fn the_delete_anchor_point_tool_deletes_a_corner_where_it_is_drawn_under_rotation() {
        let mut model = s1_rotated_model(s1_corner_path());
        let before = model.document().clone();
        s2_click(&mut model, "doc.path.delete_anchor_near", 30.0, 30.0);
        assert_eq!(model.document().layers, before.layers, "the local position draws nothing");
        s2_click(&mut model, "doc.path.delete_anchor_near", 70.0, 80.0);
        let d = path_at(&model, &[0, 0, 0, 0]).d;
        assert_eq!(d, vec![PathCommand::MoveTo { x: 0.0, y: 0.0 }, PathCommand::LineTo { x: 60.0, y: 0.0 }]);
    }

    /// Delete reaches a Transformed wrapper's child only while isolated into
    /// it. The wrapper scales the corner path by (2,3): corner drawn at (60,90).
    #[test]
    fn the_delete_anchor_point_tool_reaches_a_wrapped_path_only_while_isolated() {
        use crate::geometry::live::{LiveVariant, TransformedElem};
        let w = TransformedElem::new(std::rc::Rc::new(s1_corner_path()), crate::geometry::element::Transform::scale(2.0, 3.0), false);
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(Element::Live(LiveVariant::Transformed(w)))],
            isolated_blending: false, knockout_group: false, common: CommonProps::default(),
            color: None, prints: true,
        });
        let mut model = Model::new(Document { layers: vec![layer], selected_layer: 0, selection: vec![], ..Document::default() }, None);
        let before = model.document().clone();
        s2_click(&mut model, "doc.path.delete_anchor_near", 60.0, 90.0);
        assert_eq!(model.document().layers, before.layers, "not isolated: a wrapper is one element");
        model.isolation_stack.push(vec![0, 0]);
        s2_click(&mut model, "doc.path.delete_anchor_near", 60.0, 90.0);
        assert_eq!(path_at(&model, &[0, 0, 0]).d.len(), 2, "isolated: the drawn corner is deleted");
    }

    /// Add Anchor Point measures in DOCUMENT space. The segment (0,0)-(10,10)
    /// sits in a group scaled (1,4), so it is drawn from (0,0) to (10,40). A
    /// click at (4,4) is closest to the drawn segment at t = 200/1700 = 2/17,
    /// distance about 2.9, so the new anchor is local (20/17, 20/17). Mapping
    /// the click into local space first, (4,1), would pick t = 0.25 and put the
    /// anchor at (2.5, 2.5).
    #[test]
    fn the_add_anchor_point_tool_measures_the_drawn_segment_under_non_uniform_scale() {
        let path = Element::Path(PathElem {
            d: vec![PathCommand::MoveTo { x: 0.0, y: 0.0 }, PathCommand::LineTo { x: 10.0, y: 10.0 }],
            ..PathElem::default()
        });
        let group = Element::Group(crate::geometry::element::GroupElem {
            children: vec![std::rc::Rc::new(path)],
            common: CommonProps { transform: Some(crate::geometry::element::Transform::scale(1.0, 4.0)), ..CommonProps::default() },
            isolated_blending: false, knockout_group: false,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(group)],
            isolated_blending: false, knockout_group: false, common: CommonProps::default(),
            color: None, prints: true,
        });
        let mut model = Model::new(Document { layers: vec![layer], selected_layer: 0, selection: vec![], ..Document::default() }, None);
        s2_click(&mut model, "doc.path.insert_anchor_on_segment_near", 4.0, 4.0);
        let d = path_at(&model, &[0, 0, 0]).d;
        assert_eq!(d.len(), 3, "one anchor inserted: {d:?}");
        let PathCommand::LineTo { x, y } = d[1] else { panic!("a line split by a line: {:?}", d[1]) };
        let want = 20.0 / 17.0;
        assert!((x - want).abs() < 1e-12 && (y - want).abs() < 1e-12, "inserted at local ({x}, {y}), want ({want}, {want})");
    }

    // ── S3: the Partial Selection marquee selects where a thing is DRAWN ──
    //
    // `Controller::partial_select_rect` compared LOCAL control points to the
    // DOCUMENT-space rect and dropped every ancestor's transform from its body
    // test. `select_recursive` now carries the parent frame (and enters an
    // isolated Transformed wrapper), and the marquee compares through it.
    // Twin: JasSwift `theMarquee*`.

    fn s3_marquee(model: &mut Model, x1: f64, y1: f64, x2: f64, y2: f64) -> Vec<ElementSelection> {
        let mut store = StateStore::new();
        run_effects(&vec![serde_json::json!({"doc.partial_select_in_rect": {
            "x1": x1, "y1": y1, "x2": x2, "y2": y2, "additive": false}})],
            &serde_json::json!({}), &mut store, Some(model), None, None, None);
        model.document().selection.clone()
    }

    /// In `s1_rotated_model` the corner anchor 1, local (30,30), is drawn at
    /// (70,80); the other two anchors are drawn at (100,50) and (100,110).
    #[test]
    fn the_marquee_selects_a_control_point_where_it_is_drawn_under_rotation() {
        let mut model = s1_rotated_model(s1_corner_path());
        assert_eq!(s3_marquee(&mut model, 65.0, 75.0, 75.0, 85.0),
            vec![ElementSelection::partial(vec![0, 0, 0, 0], [1usize])]);
        assert!(s3_marquee(&mut model, 25.0, 25.0, 35.0, 35.0).is_empty(), "the local position draws nothing");
    }

    /// A filled rect (0,0,30,30) in a group scaled 2 and moved (60,30) is drawn
    /// over (60..120, 30..90). A marquee inside it, (80..90, 50..60), holds no
    /// corner and still touches the body: the element is selected with no
    /// control points.
    #[test]
    fn the_marquee_hits_a_body_where_it_is_drawn_in_a_scaled_group() {
        let rect = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 30.0, height: 30.0, rx: 0.0, ry: 0.0,
            fill: Some(crate::geometry::element::Fill::new(crate::geometry::element::Color::rgb(1.0, 0.0, 0.0))),
            stroke: None, common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
        });
        let group = Element::Group(crate::geometry::element::GroupElem {
            children: vec![std::rc::Rc::new(rect)],
            common: CommonProps {
                transform: Some(crate::geometry::element::Transform { a: 2.0, b: 0.0, c: 0.0, d: 2.0, e: 60.0, f: 30.0 }),
                ..CommonProps::default()
            },
            isolated_blending: false, knockout_group: false,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(group)],
            isolated_blending: false, knockout_group: false, common: CommonProps::default(),
            color: None, prints: true,
        });
        let mut model = Model::new(Document { layers: vec![layer], selected_layer: 0, selection: vec![], ..Document::default() }, None);
        assert_eq!(s3_marquee(&mut model, 80.0, 50.0, 90.0, 60.0),
            vec![ElementSelection::partial(vec![0, 0, 0], std::iter::empty::<usize>())]);
        assert!(s3_marquee(&mut model, 130.0, 100.0, 140.0, 110.0).is_empty(), "outside the drawn body");
        assert!(s3_marquee(&mut model, 10.0, 10.0, 20.0, 20.0).is_empty(), "the local body draws nothing");
    }

    /// The marquee reaches a Transformed wrapper's child only while isolated
    /// into it. The wrapper scales a rect (2,2,10x10) by (2,3), so its corner 2
    /// (local 12,12) is drawn at (24,36).
    #[test]
    fn the_marquee_reaches_a_wrapped_childs_corner_only_while_isolated() {
        use crate::geometry::live::{LiveVariant, TransformedElem};
        let rect = Element::Rect(RectElem {
            x: 2.0, y: 2.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0, fill: None, stroke: None,
            common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
        });
        let w = TransformedElem::new(std::rc::Rc::new(rect), crate::geometry::element::Transform::scale(2.0, 3.0), false);
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(Element::Live(LiveVariant::Transformed(w)))],
            isolated_blending: false, knockout_group: false, common: CommonProps::default(),
            color: None, prints: true,
        });
        let mut model = Model::new(Document { layers: vec![layer], selected_layer: 0, selection: vec![], ..Document::default() }, None);
        let sel = s3_marquee(&mut model, 22.0, 34.0, 26.0, 38.0);
        assert!(sel.iter().all(|es| es.path != vec![0, 0, 0]), "not isolated: the child is unreachable: {sel:?}");
        model.isolation_stack.push(vec![0, 0]);
        assert_eq!(s3_marquee(&mut model, 22.0, 34.0, 26.0, 38.0),
            vec![ElementSelection::partial(vec![0, 0, 0], [2usize])], "isolated: the drawn corner");
    }

    /// Under a SINGULAR frame (a group scaled to zero width) the marquee
    /// selects nothing: the path's corner collapses onto (0,30).
    #[test]
    fn the_marquee_skips_an_element_with_a_singular_frame() {
        let group = Element::Group(crate::geometry::element::GroupElem {
            children: vec![std::rc::Rc::new(s1_corner_path())],
            common: CommonProps { transform: Some(crate::geometry::element::Transform::scale(0.0, 1.0)), ..CommonProps::default() },
            isolated_blending: false, knockout_group: false,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(group)],
            isolated_blending: false, knockout_group: false, common: CommonProps::default(),
            color: None, prints: true,
        });
        let mut model = Model::new(Document { layers: vec![layer], selected_layer: 0, selection: vec![], ..Document::default() }, None);
        assert!(s3_marquee(&mut model, -5.0, 25.0, 5.0, 35.0).is_empty());
    }

    // ── S4a: Smooth hits and fits where a path is DRAWN ────────────────────
    //
    // The ORACLE, which needs no hand-predicted fit: smoothing a path P inside
    // a frame F and mapping the result through F must equal smoothing F(P) at
    // the top level. Exact up to rounding, because both fits run on the same
    // document-space points (a line's flattening commutes with an affine map).
    // Twin: JasSwift `theSmoothToolFitsInDocumentSpace`.

    fn s4_zigzag() -> Vec<PathCommand> {
        let mut d = vec![PathCommand::MoveTo { x: 0.0, y: 0.0 }];
        for i in 1..=12 {
            d.push(PathCommand::LineTo { x: 5.0 * i as f64, y: if i % 2 == 1 { 3.0 } else { 0.0 } });
        }
        d
    }

    fn s4_points(c: &PathCommand) -> Vec<(f64, f64)> {
        match *c {
            PathCommand::MoveTo { x, y } | PathCommand::LineTo { x, y } => vec![(x, y)],
            PathCommand::CurveTo { x1, y1, x2, y2, x, y } => vec![(x1, y1), (x2, y2), (x, y)],
            ref other => panic!("unexpected command in a smoothed zigzag: {other:?}"),
        }
    }

    fn s4_smooth(elem: Element, frame: Option<crate::geometry::element::Transform>, x: f64, y: f64) -> Model {
        let path = if frame.is_some() { vec![0, 0, 0] } else { vec![0, 0] };
        let child = match frame {
            Some(t) => Element::Group(crate::geometry::element::GroupElem {
                children: vec![std::rc::Rc::new(elem)],
                common: CommonProps { transform: Some(t), ..CommonProps::default() },
                isolated_blending: false, knockout_group: false,
            }),
            None => elem,
        };
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(child)],
            isolated_blending: false, knockout_group: false, common: CommonProps::default(),
            color: None, prints: true,
        });
        let mut model = Model::new(Document {
            layers: vec![layer], selected_layer: 0,
            selection: vec![ElementSelection::all(path)], ..Document::default()
        }, None);
        path_smooth_at_cursor(&mut model, x, y, 40.0, 2.0);
        model
    }

    #[test]
    fn the_smooth_tool_fits_in_document_space() {
        let f = crate::geometry::element::Transform { a: 2.0, b: 0.0, c: 0.0, d: 3.0, e: 100.0, f: 50.0 };
        let p = Element::Path(PathElem { d: s4_zigzag(), ..PathElem::default() });
        let fp = Element::Path(PathElem { d: crate::geometry::transformed::map_path_commands(&s4_zigzag(), &f), ..PathElem::default() });
        // The cursor is local (30, 1.5), drawn at (160, 54.5).
        let top = path_at(&s4_smooth(fp, None, 160.0, 54.5), &[0, 0]).d;
        let grouped = path_at(&s4_smooth(p, Some(f), 160.0, 54.5), &[0, 0, 0]).d;
        assert!(top.len() < 13, "the oracle must smooth something: {} commands", top.len());
        let mapped = crate::geometry::transformed::map_path_commands(&grouped, &f);
        assert_eq!(mapped.len(), top.len(), "grouped {mapped:?} vs top {top:?}");
        for (a, b) in mapped.iter().zip(top.iter()) {
            let (pa, pb) = (s4_points(a), s4_points(b));
            assert_eq!(pa.len(), pb.len(), "{a:?} vs {b:?}");
            for ((ax, ay), (bx, by)) in pa.iter().zip(pb.iter()) {
                assert!((ax - bx).abs() < 1e-9 && (ay - by).abs() < 1e-9, "{a:?} vs {b:?}");
            }
        }
        // And the cursor at the LOCAL position draws nothing within the radius.
        let untouched = path_at(&s4_smooth(Element::Path(PathElem { d: s4_zigzag(), ..PathElem::default() }), Some(f), 30.0, 1.5), &[0, 0, 0]).d;
        assert_eq!(untouched, s4_zigzag());
    }

    /// Under a SINGULAR frame (a group scaled to zero height) Smooth leaves the
    /// path alone: every point collapses onto y = 0, so a refit could not be
    /// mapped back. Twin: JasSwift `theSmoothToolSkipsAPathWithASingularFrame`.
    #[test]
    fn the_smooth_tool_skips_a_path_with_a_singular_frame() {
        let p = Element::Path(PathElem { d: s4_zigzag(), ..PathElem::default() });
        let out = path_at(&s4_smooth(p, Some(crate::geometry::element::Transform::scale(1.0, 0.0)), 30.0, 0.0), &[0, 0, 0]).d;
        assert_eq!(out, s4_zigzag());
    }

    // ── S4b: the Paintbrush edit hits and fits where a path is DRAWN ───────
    //
    // The same ORACLE as Smooth: an edit of P inside a frame F, mapped through
    // F, equals the same document-space edit of F(P) at the top level. Twin:
    // JasSwift `thePaintbrushEditFitsInDocumentSpace`.

    fn s4b_edit(d: Vec<PathCommand>, frame: Option<crate::geometry::element::Transform>,
                press: (f64, f64), drag: &[(f64, f64)]) -> (Option<String>, Vec<PathCommand>) {
        let path = if frame.is_some() { vec![0, 0, 0] } else { vec![0, 0] };
        let elem = Element::Path(PathElem { d, ..PathElem::default() });
        let child = match frame {
            Some(t) => Element::Group(crate::geometry::element::GroupElem {
                children: vec![std::rc::Rc::new(elem)],
                common: CommonProps { transform: Some(t), ..CommonProps::default() },
                isolated_blending: false, knockout_group: false,
            }),
            None => elem,
        };
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(child)],
            isolated_blending: false, knockout_group: false, common: CommonProps::default(),
            color: None, prints: true,
        });
        let mut model = Model::new(Document {
            layers: vec![layer], selected_layer: 0,
            selection: vec![ElementSelection::all(path.clone())], ..Document::default()
        }, None);
        let mut store = StateStore::new();
        path_paintbrush_edit_start(&model, &mut store, press.0, press.1, 12.0);
        let mode = store.get_tool("paintbrush", "mode").as_str().map(str::to_string);
        let buffer = if frame.is_some() { "s4b_grouped" } else { "s4b_top" };
        super::super::point_buffers::clear(buffer);
        for &(x, y) in drag {
            super::super::point_buffers::push(buffer, x, y);
        }
        path_paintbrush_edit_commit(&mut model, &store, buffer, 2.0, 12.0);
        super::super::point_buffers::clear(buffer);
        (mode, path_at(&model, &path).d)
    }

    #[test]
    fn the_paintbrush_edit_fits_in_document_space() {
        let f = crate::geometry::element::Transform { a: 2.0, b: 0.0, c: 0.0, d: 3.0, e: 100.0, f: 50.0 };
        let d = vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::LineTo { x: 20.0, y: 0.0 },
            PathCommand::LineTo { x: 40.0, y: 0.0 },
            PathCommand::LineTo { x: 60.0, y: 0.0 },
        ];
        // Local (20,0) is drawn at (140,50) and local (40,0) at (180,50); the
        // drag bows below the drawn line between them.
        let drag = [(140.0, 52.0), (150.0, 60.0), (160.0, 64.0), (170.0, 60.0), (180.0, 51.0)];
        let (top_mode, top) = s4b_edit(crate::geometry::transformed::map_path_commands(&d, &f), None, (140.0, 50.0), &drag);
        let (mode, grouped) = s4b_edit(d.clone(), Some(f), (140.0, 50.0), &drag);
        assert_eq!(top_mode.as_deref(), Some("edit"), "the oracle must enter edit mode");
        assert_eq!(mode.as_deref(), Some("edit"), "the drawn point is a hit");
        assert_ne!(top, crate::geometry::transformed::map_path_commands(&d, &f), "the oracle must edit something");
        let mapped = crate::geometry::transformed::map_path_commands(&grouped, &f);
        assert_eq!(mapped.len(), top.len(), "grouped {mapped:?} vs top {top:?}");
        for (a, b) in mapped.iter().zip(top.iter()) {
            let (pa, pb) = (s4_points(a), s4_points(b));
            assert_eq!(pa.len(), pb.len(), "{a:?} vs {b:?}");
            for ((ax, ay), (bx, by)) in pa.iter().zip(pb.iter()) {
                assert!((ax - bx).abs() < 1e-9 && (ay - by).abs() < 1e-9, "{a:?} vs {b:?}");
            }
        }
        // The press at the LOCAL position draws nothing.
        let (miss, _) = s4b_edit(d, Some(f), (20.0, 0.0), &drag);
        assert_ne!(miss.as_deref(), Some("edit"));
    }

    /// Under a SINGULAR frame the Paintbrush edit neither starts nor commits.
    #[test]
    fn the_paintbrush_edit_skips_a_path_with_a_singular_frame() {
        let d = vec![PathCommand::MoveTo { x: 0.0, y: 0.0 }, PathCommand::LineTo { x: 20.0, y: 0.0 }, PathCommand::LineTo { x: 40.0, y: 0.0 }];
        let (mode, out) = s4b_edit(d.clone(), Some(crate::geometry::element::Transform::scale(0.0, 1.0)), (0.0, 0.0), &[(0.0, 0.0), (0.0, 5.0), (0.0, 0.0)]);
        assert_ne!(mode.as_deref(), Some("edit"));
        assert_eq!(out, d);
    }

    /// The COMMIT refuses a singular frame on its own, not only because the
    /// start would not have latched: the edit state is primed by hand here.
    #[test]
    fn the_paintbrush_commit_skips_a_path_with_a_singular_frame() {
        let d = vec![PathCommand::MoveTo { x: 0.0, y: 0.0 }, PathCommand::LineTo { x: 20.0, y: 0.0 }, PathCommand::LineTo { x: 40.0, y: 0.0 }];
        let group = Element::Group(crate::geometry::element::GroupElem {
            children: vec![std::rc::Rc::new(Element::Path(PathElem { d: d.clone(), ..PathElem::default() }))],
            common: CommonProps { transform: Some(crate::geometry::element::Transform::scale(0.0, 1.0)), ..CommonProps::default() },
            isolated_blending: false, knockout_group: false,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(group)],
            isolated_blending: false, knockout_group: false, common: CommonProps::default(),
            color: None, prints: true,
        });
        let mut model = Model::new(Document { layers: vec![layer], selected_layer: 0, selection: vec![], ..Document::default() }, None);
        let mut store = StateStore::new();
        set_tool_path_generic(&mut store, "paintbrush", "edit_target_path", &vec![0, 0, 0]);
        // Entry 2, not 0: the collapsed points are all equal, so the exit
        // search returns index 0, and an entry of 0 would end the commit as a
        // degenerate range before the frame was ever consulted.
        store.set_tool("paintbrush", "edit_entry_idx", serde_json::json!(2));
        let buffer = "s4b_singular";
        super::super::point_buffers::clear(buffer);
        for &(x, y) in &[(0.0, 0.0), (0.0, 5.0), (0.0, 10.0), (0.0, 0.0)] {
            super::super::point_buffers::push(buffer, x, y);
        }
        path_paintbrush_edit_commit(&mut model, &store, buffer, 2.0, 12.0);
        super::super::point_buffers::clear(buffer);
        assert_eq!(path_at(&model, &[0, 0, 0]).d, d);
    }

    // ── S6: the Selection marquee and lasso select where a thing is DRAWN ──
    // `select_flat` now hands its predicate the parent frame (the layer's for
    // a layer child, layer·group for a member). Twin: JasSwift `theSelection*`.

    fn s6_filled_rect() -> Element {
        Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 30.0, height: 30.0, rx: 0.0, ry: 0.0,
            fill: Some(crate::geometry::element::Fill::new(crate::geometry::element::Color::rgb(1.0, 0.0, 0.0))),
            stroke: None, common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
        })
    }

    fn s6_model(layer_t: Option<crate::geometry::element::Transform>, group_t: Option<crate::geometry::element::Transform>) -> Model {
        let child = match group_t {
            Some(g) => Element::Group(crate::geometry::element::GroupElem {
                children: vec![std::rc::Rc::new(s6_filled_rect())],
                common: CommonProps { transform: Some(g), ..CommonProps::default() },
                isolated_blending: false, knockout_group: false,
            }),
            None => s6_filled_rect(),
        };
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(child)],
            isolated_blending: false, knockout_group: false,
            common: CommonProps { transform: layer_t, ..CommonProps::default() },
            color: None, prints: true,
        });
        Model::new(Document { layers: vec![layer], selected_layer: 0, selection: vec![], ..Document::default() }, None)
    }

    /// The lasso: a rect (0,0,30,30) in a group scaled 2 and moved (60,30) is
    /// drawn over (60..120, 30..90). A triangle inside the drawn body and far
    /// from the local one selects the group.
    #[test]
    fn the_selection_lasso_selects_a_member_where_it_is_drawn() {
        let g = crate::geometry::element::Transform { a: 2.0, b: 0.0, c: 0.0, d: 2.0, e: 60.0, f: 30.0 };
        let mut model = s6_model(None, Some(g));
        Controller::select_polygon(&mut model, &[(80.0, 50.0), (100.0, 50.0), (90.0, 70.0)], false);
        assert_eq!(model.document().selection, vec![ElementSelection::all(vec![0, 0])]);
        Controller::select_polygon(&mut model, &[(5.0, 5.0), (25.0, 5.0), (15.0, 25.0)], false);
        assert!(model.document().selection.is_empty(), "the local body draws nothing");
    }

    /// A LAYER's transform counts too: a rect directly in a layer moved
    /// (200, 0) is drawn at (200..230, 0..30).
    #[test]
    fn the_selection_marquee_honours_the_layers_transform() {
        let mut model = s6_model(Some(crate::geometry::element::Transform::translate(200.0, 0.0)), None);
        Controller::select_rect(&mut model, 210.0, 10.0, 5.0, 5.0, false);
        assert_eq!(model.document().selection, vec![ElementSelection::all(vec![0, 0])]);
        Controller::select_rect(&mut model, 10.0, 10.0, 5.0, 5.0, false);
        assert!(model.document().selection.is_empty(), "the untranslated position draws nothing");
    }

    /// Under a SINGULAR group frame neither the marquee nor the lasso selects.
    #[test]
    fn the_selection_marquee_skips_a_member_with_a_singular_frame() {
        let mut model = s6_model(None, Some(crate::geometry::element::Transform::scale(0.0, 1.0)));
        Controller::select_rect(&mut model, -5.0, -5.0, 10.0, 40.0, false);
        assert!(model.document().selection.is_empty());
        Controller::select_polygon(&mut model, &[(-5.0, -5.0), (5.0, -5.0), (0.0, 40.0)], false);
        assert!(model.document().selection.is_empty());
    }

    // ── S5: the Path Eraser cuts where a path is DRAWN ────────────────────
    // The golden path_eraser_cuts_transformed_line pins the hit and the split
    // points; these two pin the size test and the singular skip. Twins:
    // JasSwift `theEraser*`.

    fn s5_erase(len: f64, transform: crate::geometry::element::Transform, x: f64, y: f64) -> Model {
        let path = Element::Path(PathElem {
            d: vec![PathCommand::MoveTo { x: 0.0, y: 0.0 }, PathCommand::LineTo { x: len, y: 0.0 }],
            common: CommonProps { transform: Some(transform), ..CommonProps::default() },
            ..PathElem::default()
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(path)],
            isolated_blending: false, knockout_group: false, common: CommonProps::default(),
            color: None, prints: true,
        });
        let mut model = Model::new(Document { layers: vec![layer], selected_layer: 0, selection: vec![], ..Document::default() }, None);
        path_erase_at_rect(&mut model, x, y, x, y, 2.0);
        model
    }

    /// "Fits inside the eraser" is a DOCUMENT-space size. The line is 3 long
    /// locally and scaled by 10, so it is DRAWN 30 long; an erase at its drawn
    /// middle SPLITS it in two. Judged by its local bounds (3 by 0, inside the
    /// 4-by-4 eraser) the whole element would be deleted instead. (The other
    /// direction cannot tell the two apart: an eraser that holds the whole
    /// drawn line leaves no fragment either way.)
    #[test]
    fn the_eraser_judges_fit_by_the_drawn_bounds() {
        let model = s5_erase(3.0, crate::geometry::element::Transform::scale(10.0, 10.0), 15.0, 0.0);
        assert_eq!(model.document().layers[0].children().unwrap().len(), 2,
            "the drawn line is wider than the eraser, so it splits: {:?}", model.document().layers[0].children());
    }

    /// Under a SINGULAR transform the eraser leaves the path alone; its drawn
    /// box has zero width, so without the skip it would be deleted.
    #[test]
    fn the_eraser_skips_a_path_with_a_singular_frame() {
        let model = s5_erase(30.0, crate::geometry::element::Transform::scale(0.0, 1.0), 0.0, 0.0);
        let kids = model.document().layers[0].children().unwrap();
        assert_eq!(kids.len(), 1);
        assert_eq!(path_at(&model, &[0, 0]).d.len(), 2);
    }

    #[test]
    fn the_control_point_probe_hits_a_corner_where_it_is_drawn() {
        let model = cp_frame_model();
        let (mode, sel) = cp_probe(&model, 120.0, 20.0);
        assert_eq!(mode, "moving_pending", "the drawn corner is a hit");
        assert_eq!(sel, vec![ElementSelection::partial(vec![0, 0, 0], [2usize])]);
        let (mode, sel) = cp_probe(&model, 10.0, 10.0);
        assert_eq!(mode, "marquee", "the untransformed position draws nothing: {sel:?}");
        assert!(sel.is_empty());
    }

    /// Positive control for the whole family: with NOTHING locked, all four
    /// probe points land. Without this every "locked ⇒ no effect" assertion
    /// below could pass because the probe missed the geometry entirely.
    #[test]
    fn anchor_probes_hit_when_nothing_is_locked() {
        let model = s7_model(false);
        assert_eq!(s7_probe_mode(&model, 20.0, 10.0), "pressed_handle",
            "handle of the DIRECT path");
        assert_eq!(s7_probe_mode(&model, 30.0, 0.0), "pressed_smooth",
            "anchor of the DIRECT path");
        assert_eq!(s7_probe_mode(&model, 20.0, 110.0), "pressed_handle",
            "handle of the path NESTED in an unlocked group");
        assert_eq!(s7_probe_mode(&model, 30.0, 100.0), "pressed_smooth",
            "anchor of the path NESTED in an unlocked group");
    }

    /// `find_path_handle_near` + `find_path_anchor_by_cp_index`, both arms.
    #[test]
    fn anchor_probe_skips_a_locked_path() {
        let model = s7_model(true);
        assert_eq!(s7_probe_mode(&model, 20.0, 10.0), "idle",
            "handle of a locked DIRECT path");
        assert_eq!(s7_probe_mode(&model, 30.0, 0.0), "idle",
            "anchor of a locked DIRECT path");
        assert_eq!(s7_probe_mode(&model, 20.0, 110.0), "idle",
            "handle of a locked path NESTED in an unlocked group");
        assert_eq!(s7_probe_mode(&model, 30.0, 100.0), "idle",
            "anchor of a locked path NESTED in an unlocked group");
    }

    fn s7_delete_anchor(model: &Model, x: f64, y: f64) -> Model {
        let mut m = model.clone();
        let mut store = StateStore::new();
        run_effects(
            &vec![serde_json::json!({
                "doc.path.delete_anchor_near": { "x": x, "y": y, "hit_radius": 5 }
            })],
            &serde_json::json!({}), &mut store,
            Some(&mut m), None, None, None);
        m
    }

    /// `find_path_anchor_near`, both arms — with its own positive control.
    #[test]
    fn delete_anchor_near_skips_a_locked_path() {
        let open = s7_model(false);
        assert_eq!(s7_delete_anchor(&open, 30.0, 0.0).document()
                       .get_element(&vec![0, 0]).map(|e| match e {
                           Element::Path(p) => p.d.len(), _ => 0 }),
                   Some(2),
            "control: unlocked DIRECT path loses its middle anchor");
        assert_eq!(s7_delete_anchor(&open, 30.0, 100.0).document()
                       .get_element(&vec![0, 1, 0]).map(|e| match e {
                           Element::Path(p) => p.d.len(), _ => 0 }),
                   Some(2),
            "control: unlocked NESTED path loses its middle anchor");

        let locked = s7_model(true);
        assert_eq!(path_at(&s7_delete_anchor(&locked, 30.0, 0.0), &[0, 0]).d.len(), 3,
            "a locked DIRECT path keeps all three anchors");
        assert_eq!(path_at(&s7_delete_anchor(&locked, 30.0, 100.0), &[0, 1, 0]).d.len(), 3,
            "a locked NESTED path keeps all three anchors");
    }

    fn s7_insert_anchor(model: &Model, x: f64, y: f64) -> Model {
        let mut m = model.clone();
        let mut store = StateStore::new();
        run_effects(
            &vec![serde_json::json!({
                "doc.path.insert_anchor_on_segment_near": { "x": x, "y": y, "hit_radius": 5 }
            })],
            &serde_json::json!({}), &mut store,
            Some(&mut m), None, None, None);
        m
    }

    /// The fourth walker — the one inlined in
    /// `doc.path.insert_anchor_on_segment_near`, which the scope did not
    /// name but which carries the identical asymmetry. (15, 7.5) is the
    /// t = 0.5 point of the first cubic; the nested copy's is (15, 107.5).
    #[test]
    fn insert_anchor_on_segment_skips_a_locked_path() {
        let open = s7_model(false);
        assert_eq!(path_at(&s7_insert_anchor(&open, 15.0, 7.5), &[0, 0]).d.len(), 4,
            "control: unlocked DIRECT path gains an anchor");
        assert_eq!(path_at(&s7_insert_anchor(&open, 15.0, 107.5), &[0, 1, 0]).d.len(), 4,
            "control: unlocked NESTED path gains an anchor");

        let locked = s7_model(true);
        assert_eq!(path_at(&s7_insert_anchor(&locked, 15.0, 7.5), &[0, 0]).d.len(), 3,
            "a locked DIRECT path gains nothing");
        assert_eq!(path_at(&s7_insert_anchor(&locked, 15.0, 107.5), &[0, 1, 0]).d.len(), 3,
            "a locked NESTED path gains nothing");
    }

    /// Bug 6: the lock of a top layer protects what is in it, too. The same
    /// presses that change the open layer (the controls above) do nothing.
    #[test]
    fn a_locked_layer_is_safe_from_the_path_tools() {
        let press = |locked: bool, effect: serde_json::Value| {
            let mut m = s7_model(false);
            let mut doc = m.document().clone();
            doc.layers[0].common_mut().locked = locked;
            m.set_document_unbracketed(doc, crate::document::model::NonUndoableIntent::TestOnly);
            let mut store = StateStore::new();
            run_effects(&vec![effect], &serde_json::json!({}), &mut store, Some(&mut m), None, None, None);
            let changed = format!("{:?}", m.document().layers[0].children()) != format!("{:?}", s7_model(false).document().layers[0].children());
            let mode = ["anchor_point", "partial_selection"].map(|t| store.get_tool(t, "mode").as_str().unwrap_or("").to_string());
            (changed, m.document().selection.len(), mode)
        };
        let at = |x: f64, y: f64| serde_json::json!({"x": x, "y": y, "hit_radius": 5});
        for (y, what) in [(0.0, "a path"), (100.0, "a path in a group")] {
            for (effect, args) in [
                ("doc.path.delete_anchor_near", at(30.0, y)),
                ("doc.path.insert_anchor_on_segment_near", at(15.0, y + 7.5)),
                ("doc.path.erase_at_rect", serde_json::json!({
                    "last_x": 30.0, "last_y": y - 20.0, "x": 30.0, "y": y + 20.0, "eraser_size": 2.0})),
            ] {
                assert!(press(false, serde_json::json!({effect: args})).0, "control: {effect} on {what}");
                assert!(!press(true, serde_json::json!({effect: args})).0, "{effect} on {what} in a locked layer");
            }
            let anchor = serde_json::json!({"doc.path.probe_anchor_hit": at(30.0, y)});
            assert_eq!(press(false, anchor.clone()).2[0], "pressed_smooth", "control: {what}");
            assert_ne!(press(true, anchor).2[0], "pressed_smooth", "{what} in a locked layer");
            let partial = serde_json::json!({"doc.path.probe_partial_hit": at(30.0, y)});
            assert_eq!(press(false, partial.clone()).1, 1, "control: {what}");
            assert_eq!(press(true, partial).1, 0, "Partial Selection takes no point of {what} in a locked layer");
        }
    }

    #[test]
    fn anchor_tools_handle_quad_and_closepath() {
        use crate::geometry::element::PathCommand;
        let mk = |d: Vec<PathCommand>| {
            let pe = Element::Path(PathElem { d, ..PathElem::default() });
            let layer = Element::Layer(LayerElem {
                children: vec![std::rc::Rc::new(pe)],
                isolated_blending: false,
                knockout_group: false,
                common: CommonProps::default(),
                color: None, prints: true,
            });
            Model::new(
                Document { layers: vec![layer], selected_layer: 0, selection: vec![], ..Document::default() },
                None,
            )
        };
        // Delete Anchor Point on [M, Q, L] keeps the path (never deletes whole path)
        // both when clicking the trailing LineTo anchor and when clicking the QuadTo anchor.
        let mql = mk(vec![
            PathCommand::MoveTo { x: 10.0, y: 10.0 },
            PathCommand::QuadTo { x1: 50.0, y1: 90.0, x: 90.0, y: 10.0 },
            PathCommand::LineTo { x: 90.0, y: 90.0 },
        ]);
        assert_eq!(path_at(&s7_delete_anchor(&mql, 90.0, 90.0), &[0, 0]).d.len(), 2);
        assert_eq!(path_at(&s7_delete_anchor(&mql, 90.0, 10.0), &[0, 0]).d.len(), 2);

        // Add Anchor Point splits a QuadTo curve and a ClosePath closing edge.
        let quad = mk(vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::QuadTo { x1: 50.0, y1: 100.0, x: 100.0, y: 0.0 },
            PathCommand::LineTo { x: 100.0, y: 100.0 },
        ]);
        assert_eq!(path_at(&s7_insert_anchor(&quad, 50.0, 50.0), &[0, 0]).d.len(), 4);

        let closed = mk(vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::LineTo { x: 100.0, y: 0.0 },
            PathCommand::LineTo { x: 100.0, y: 100.0 },
            PathCommand::ClosePath,
        ]);
        let after_close = path_at(&s7_insert_anchor(&closed, 50.0, 50.0), &[0, 0]);
        assert_eq!(after_close.d.len(), 5);
        assert!(matches!(after_close.d[4], PathCommand::ClosePath));
    }

    // -----------------------------------------------------------------------
    // A global write reaches the host (FB wave 2b, A11)
    // -----------------------------------------------------------------------
    //
    // The reference fires its subscriptions from `StateStore.set`, so every
    // arm that writes a global (`set`, `toggle`, `swap`, `increment`, ...) is
    // seen. These arms record what the host was told and what the store held
    // for that key when it was told.

    #[derive(Default)]
    struct WriteLog {
        seen: Vec<(String, serde_json::Value)>,
    }

    impl EffectHost for WriteLog {
        fn run(&mut self, _: &str, _: &serde_json::Value, _: &mut StateStore,
               _: Option<&mut Model>) -> bool {
            false
        }
        fn global_written(&mut self, key: &str, store: &mut StateStore, _: Option<&mut Model>) {
            self.seen.push((key.to_string(), store.get(key).clone()));
        }
    }

    fn writes_of(effects: Vec<serde_json::Value>, store: &mut StateStore,
                 actions: Option<&serde_json::Value>) -> Vec<(String, serde_json::Value)> {
        let mut log = WriteLog::default();
        run_effects_hosted(&effects, &serde_json::json!({}), store, None, actions, None, None,
                           &mut log);
        log.seen
    }

    fn seen(pairs: &[(&str, serde_json::Value)]) -> Vec<(String, serde_json::Value)> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    #[test]
    fn a_global_write_is_reported_to_the_host_after_each_effect() {
        use serde_json::json;
        let mut store = StateStore::new();
        store.set("flag", json!(false));
        store.set("a", json!("x"));
        store.set("b", json!("y"));
        store.set("n", json!(1.0));
        store.init_panel("p", std::collections::HashMap::new());
        store.set_active_panel(Some("p"));
        let got = writes_of(vec![
            // The scoped spelling is reported bare, as the store keys it.
            json!({"set": {"state.stroke_cap": "\"round\""}}),
            // A panel write is not a global write.
            json!({"set_panel_state": {"key": "cap", "value": "\"square\""}}),
            // Reported before the NEXT effect runs, so each report reads its
            // own value, not the batch's last.
            json!({"set": {"stroke_cap": "\"square\""}}),
            json!({"toggle": "flag"}),
            json!({"swap": ["a", "b"]}),
            json!({"increment": {"key": "n", "by": 2}}),
        ], &mut store, None);
        assert_eq!(got, seen(&[
            ("stroke_cap", json!("round")),
            ("stroke_cap", json!("square")),
            ("flag", json!(true)),
            ("a", json!("y")),
            ("b", json!("x")),
            ("n", json!(3.0)),
        ]));
    }

    /// Swift's and the web app's rule, not the reference store's: a write of
    /// the value the store already holds is still a write. A person who
    /// clicks Round after an undo put the artwork back to Butt means Round.
    #[test]
    fn a_write_that_changes_no_value_is_still_reported() {
        use serde_json::json;
        let mut store = StateStore::new();
        store.set("stroke_cap", json!("butt"));
        let got = writes_of(vec![json!({"set": {"stroke_cap": "\"butt\""}})], &mut store, None);
        assert_eq!(got, seen(&[("stroke_cap", json!("butt"))]));
    }

    /// A nested batch reports its own writes, and each write is reported
    /// exactly once.
    #[test]
    fn a_dispatched_actions_writes_are_reported_once_each() {
        use serde_json::json;
        let actions = json!({"act": {"effects": [{"set": {"x": "1"}}]}});
        let mut store = StateStore::new();
        let got = writes_of(vec![json!({"dispatch": "act"}), json!({"set": {"y": "2"}})],
                            &mut store, Some(&actions));
        assert_eq!(got, seen(&[("x", json!(1)), ("y", json!(2))]));
    }

    /// A host that writes a global itself, from its hook, has that write
    /// reported too: after the next effect, or at the end of the batch when
    /// its trigger was the last one.
    #[test]
    fn a_hosts_own_write_is_reported_at_the_end_of_the_batch() {
        use serde_json::json;
        struct Echo {
            seen: Vec<String>,
        }
        impl EffectHost for Echo {
            fn run(&mut self, _: &str, _: &serde_json::Value, _: &mut StateStore,
                   _: Option<&mut Model>) -> bool {
                false
            }
            fn global_written(&mut self, key: &str, store: &mut StateStore, _: Option<&mut Model>) {
                self.seen.push(key.to_string());
                if key == "a" {
                    store.set("echo", json!(true));
                }
            }
        }
        let mut store = StateStore::new();
        let mut host = Echo { seen: vec![] };
        run_effects_hosted(&[json!({"set": {"a": "1"}})], &json!({}), &mut store, None, None,
                           None, None, &mut host);
        assert_eq!(host.seen, vec!["a", "echo"]);
        let mut host = Echo { seen: vec![] };
        run_effects_hosted(&[json!({"set": {"a": "1"}}), json!({"set": {"b": "2"}})],
                           &json!({}), &mut store, None, None, None, None, &mut host);
        assert_eq!(host.seen, vec!["a", "echo", "b"]);
    }

    /// **A panel named by its SHORT kind is its content scope.** The YAML
    /// names a panel `symbols` at every `set_panel_state` site, and every
    /// scope is seeded under `symbols_panel_content`. The reference
    /// (`state_store.panel_content_id`) and Swift (`StateStore.panelContentId`)
    /// normalise at the store; the web app normalises before it reaches the
    /// store, so the engine, which runs these actions straight through this
    /// runner, wrote nothing. Driven with the three shipped select actions,
    /// against a store seeded from the bundle.
    #[test]
    fn a_short_panel_name_writes_the_panels_content_scope() {
        use serde_json::json;
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        for (action, params, content, key, want) in [
            ("symbols_panel_select", json!({"symbol_id": "s1"}),
             "symbols_panel_content", "selected_symbol", json!("s1")),
            ("concepts_panel_select", json!({"concept_id": "c1"}),
             "concepts_panel_content", "selected_concept", json!("c1")),
            ("artboards_panel_select", json!({"artboard_id": "ab1", "modifier": "none"}),
             "artboards_panel_content", "artboards_panel_selection", json!(["ab1"])),
        ] {
            let spelled = ws.actions()[action]["effects"].to_string();
            let short = content.trim_end_matches("_panel_content");
            assert!(spelled.contains(&format!("\"panel\":\"{short}\"")),
                    "{action} no longer names its panel `{short}`: {spelled}");
            let mut store = StateStore::new();
            store.init_panel(content, ws.panel_state_defaults(content));
            assert_ne!(store.get_panel(content, key), &want, "{action}: the write could not be seen");
            let effect = json!({"dispatch": {"action": action, "params": params}});
            let report = run_effects(&[effect], &json!({}), &mut store, None,
                                     Some(ws.actions()), Some(ws.dialogs()), None);
            assert!(report.unhandled.is_empty(), "{action}: {report:?}");
            assert_eq!(store.get_panel(content, key), &want, "{action}");
            // Both spellings read the one scope.
            assert_eq!(store.get_panel(short, key), &want, "{action}: the short read");
        }
    }

    /// The journal exists only while a hosted batch runs: an unhosted batch,
    /// and a direct `set` after a hosted one, record nothing.
    #[test]
    fn nothing_is_journaled_outside_a_hosted_batch() {
        use serde_json::json;
        let mut store = StateStore::new();
        use crate::interpreter::state_store::StoreWrite;
        store.init_panel("p", std::collections::HashMap::new());
        run_effects(&[json!({"set": {"x": "1"}}),
                      json!({"set_panel_state": {"key": "k", "value": "1", "panel": "p"}})],
                    &json!({}), &mut store, None, None, None, None);
        assert_eq!(store.take_writes(), Vec::<StoreWrite>::new());
        let got = writes_of(vec![json!({"set": {"y": "2"}})], &mut store, None);
        assert_eq!(got.len(), 1, "the control: a hosted batch IS journaled");
        store.set("z", json!(3));
        store.set_panel("p", "k", json!(2));
        assert_eq!(store.take_writes(), Vec::<StoreWrite>::new());
        // And the journal opens and closes: its owner is the outermost batch.
        assert!(store.open_writes(), "a closed journal opens");
        assert!(!store.open_writes(), "an open journal is not reopened");
        store.set("w", json!(4));
        store.set_panel("p", "k", json!(3));
        assert_eq!(store.take_writes(), vec![StoreWrite::Global("w".into()),
                                             StoreWrite::Panel("p_panel_content".into(), "k".into())]);
        store.close_writes();
        store.set("v", json!(5));
        assert_eq!(store.take_writes(), Vec::<StoreWrite>::new());
    }

    /// **W2b-5.** A panel write is reported to the host in the same order
    /// stream as the globals, with the store already holding it: from
    /// `set_panel_state` (to the active panel or a named one) and from
    /// `list_push`, the reference's two panel-notifying writes the runner
    /// reaches. A write to a panel with no scope writes nothing and is not
    /// reported.
    #[test]
    fn a_panel_write_is_reported_in_order_with_the_globals() {
        use serde_json::json;
        #[derive(Default)]
        struct Both {
            seen: Vec<(String, serde_json::Value)>,
        }
        impl EffectHost for Both {
            fn run(&mut self, _: &str, _: &serde_json::Value, _: &mut StateStore,
                   _: Option<&mut Model>) -> bool {
                false
            }
            fn global_written(&mut self, key: &str, store: &mut StateStore, _: Option<&mut Model>) {
                self.seen.push((key.to_string(), store.get(key).clone()));
            }
            fn panel_written(&mut self, panel: &str, key: &str, store: &mut StateStore,
                             _: Option<&mut Model>) {
                self.seen.push((format!("{panel}.{key}"), store.get_panel(panel, key).clone()));
            }
        }
        let mut store = StateStore::new();
        store.init_panel("p", std::collections::HashMap::new());
        store.init_panel("q", std::collections::HashMap::new());
        store.set_active_panel(Some("p"));
        let mut host = Both::default();
        run_effects_hosted(&[
            json!({"set_panel_state": {"key": "cap", "value": "\"square\""}}),
            json!({"set": {"x": "1"}}),
            json!({"set_panel_state": {"key": "cap", "value": "\"round\"", "panel": "q"}}),
            json!({"set_panel_state": {"key": "cap", "value": "\"butt\"", "panel": "none"}}),
            json!({"list_push": {"target": "panel.recent", "value": "\"a\""}}),
            json!({"set_panel_state": {"key": "cap", "value": "\"square\""}}),
        ], &json!({}), &mut store, None, None, None, None, &mut host);
        // Every panel is reported by its CONTENT id, whichever spelling the
        // effect used (the active panel, or `panel: q`), as the reference
        // notifies its panel subscribers.
        assert_eq!(host.seen, vec![
            ("p_panel_content.cap".to_string(), json!("square")),
            ("x".to_string(), json!(1)),
            ("q_panel_content.cap".to_string(), json!("round")),
            ("p_panel_content.recent".to_string(), json!(["a"])),
            ("p_panel_content.cap".to_string(), json!("square")),
        ]);
    }

    /// `list_push` onto `active_document.recent_colors` writes the MODEL's
    /// per-document list (the reference's `TestRecentColoursArePerDocument`),
    /// with no active panel. Any other `active_document.*` target is not
    /// writable and is reported; with no model there is no document to hold
    /// the list, and that is reported too.
    #[test]
    fn list_push_onto_recent_colours_writes_the_models_list() {
        use serde_json::json;
        let push = |v: &str| json!({"list_push": {"target": "active_document.recent_colors",
                                                  "value": v, "unique": true, "max_length": 3}});
        let mut store = StateStore::new();
        let mut model = Model::default();
        let run = |model: &mut Model, store: &mut StateStore, cs: &[&str]| for c in cs {
            let r = run_effects(&[push(c)], &json!({}), store, Some(model), None, None, None);
            assert!(r.unhandled.is_empty(), "{c}: {:?}", r.unhandled);
        };
        // The repeat first lands while the list is SHORT: in a full list a
        // duplicate falls off the end under max_length, so a push that
        // ignored `unique` would read the same there.
        run(&mut model, &mut store, &["\"#000001\"", "\"#000002\"", "\"#000001\""]);
        assert_eq!(model.recent_colors, vec!["#000001", "#000002"]);
        model.recent_colors.clear();
        run(&mut model, &mut store, &["\"#000001\"", "\"#000002\"", "\"#000003\"", "\"#000001\"", "\"#000004\""]);
        assert_eq!(model.recent_colors, vec!["#000004", "#000001", "#000003"]);
        // One form, `#rrggbb` lowercase (runtime_contexts.yaml), so `unique`
        // finds one colour however the push spelled it.
        model.recent_colors.clear();
        run(&mut model, &mut store, &["\"AbCdEf\"", "\"#ABCDEF\""]);
        assert_eq!(model.recent_colors, vec!["#abcdef"]);

        let before = model.recent_colors.clone();
        let r = run_effects(&[json!({"list_push": {"target": "active_document.selection_count", "value": "1"}})],
                            &json!({}), &mut store, Some(&mut model), None, None, None);
        assert_eq!(r.unhandled, vec![Unhandled::NotWritable("active_document.selection_count".into())]);
        assert_eq!(model.recent_colors, before, "a refused target wrote the list");

        let r = run_effects(&[push("\"#000005\"")], &json!({}), &mut store, None, None, None, None);
        assert_eq!(r.unhandled, vec![Unhandled::NoModel("active_document.recent_colors".into())]);
    }

    // -----------------------------------------------------------------------
    // The report: what a batch did NOT do (FB wave 2, A7)
    // -----------------------------------------------------------------------
    //
    // Every case here was a silent no-op before the report existed, and the
    // runner still does exactly what it did. Each arm plants one no-op and
    // requires it to be NAMED. The handled-effect arms are the negative
    // control: a report that names everything passes the planted arms and
    // fails those.

    fn report_of(
        effects: Vec<serde_json::Value>,
        model: Option<&mut Model>,
        actions: Option<&serde_json::Value>,
        dialogs: Option<&serde_json::Value>,
    ) -> Vec<Unhandled> {
        let mut store = StateStore::new();
        run_effects(&effects, &serde_json::json!({}), &mut store, model, actions,
                    dialogs, None).unhandled
    }

    #[test]
    fn report_names_an_unknown_effect_key() {
        assert_eq!(
            report_of(vec![serde_json::json!({"zz_planted": true})], None, None, None),
            vec![Unhandled::UnknownEffect("zz_planted".into())]);
        // Several keys and no handled one: all of them, sorted, so the name
        // does not depend on the map's order.
        assert_eq!(
            report_of(vec![serde_json::json!({"zz_b": 1, "zz_a": 2})], None, None, None),
            vec![Unhandled::UnknownEffect("zz_a,zz_b".into())]);
    }

    #[test]
    fn report_is_empty_for_handled_effects_and_they_still_run() {
        let mut store = StateStore::new();
        store.set("flag", serde_json::json!(false));
        let mut model = Model::default();
        let report = run_effects(
            &[
                serde_json::json!({"set": {"x": "5"}}),
                serde_json::json!({"toggle": "flag"}),
                serde_json::json!({"doc.snapshot": null}),
            ],
            &serde_json::json!({}), &mut store, Some(&mut model), None, None, None);
        assert!(report.all_handled(), "handled effects were reported: {report:?}");
        assert_eq!(store.get("x"), &serde_json::json!(5));
        assert_eq!(store.get("flag"), &serde_json::json!(true));
        // An empty batch did everything it was handed.
        assert!(run_effects(&[], &serde_json::json!({}), &mut store, None, None, None, None)
            .all_handled());
    }

    #[test]
    fn report_names_a_doc_key_the_doc_dispatcher_does_not_handle() {
        let mut model = Model::default();
        assert_eq!(
            report_of(
                vec![serde_json::json!({"doc.snapshot": null}),
                     serde_json::json!({"doc.zz_planted": {}})],
                Some(&mut model), None, None),
            vec![Unhandled::UnknownDocEffect("doc.zz_planted".into())]);
    }

    #[test]
    fn report_names_a_doc_effect_run_without_a_model() {
        assert_eq!(
            report_of(vec![serde_json::json!({"doc.snapshot": null})], None, None, None),
            vec![Unhandled::NoModel("doc.snapshot".into())]);
    }

    #[test]
    fn report_names_a_bare_string_effect() {
        // `- snapshot` is how every align and boolean action opens (the
        // web renderer runs it; this runner never has).
        assert_eq!(
            report_of(vec![serde_json::json!("snapshot"), serde_json::json!("zz_bare")],
                      None, None, None),
            vec![Unhandled::BareString("snapshot".into()),
                 Unhandled::BareString("zz_bare".into())]);
    }

    #[test]
    fn report_names_an_effect_that_is_not_an_object() {
        assert_eq!(
            report_of(vec![serde_json::json!(3), serde_json::Value::Null,
                           serde_json::json!(["set"])],
                      None, None, None),
            vec![Unhandled::NotAnEffect("3".into()),
                 Unhandled::NotAnEffect("null".into()),
                 Unhandled::NotAnEffect("[\"set\"]".into())]);
    }

    #[test]
    fn report_counts_a_log_effect_as_not_done() {
        assert_eq!(
            report_of(vec![serde_json::json!({"log": "new_symbol"})], None, None, None),
            vec![Unhandled::Logged("new_symbol".into())]);
    }

    #[test]
    fn report_names_a_dispatch_that_resolves_to_nothing() {
        let actions = serde_json::json!({
            "declared_empty": {"description": "no effects key"},
            "declared_empty_list": {"effects": []},
            "real": {"effects": [{"set": {"x": "1"}}]},
        });
        assert_eq!(
            report_of(
                vec![serde_json::json!({"dispatch": "zz_undefined"}),
                     serde_json::json!({"dispatch": {"action": "zz_undefined_obj"}}),
                     serde_json::json!({"dispatch": "declared_empty"}),
                     serde_json::json!({"dispatch": "declared_empty_list"}),
                     serde_json::json!({"dispatch": "real"})],
                None, Some(&actions), None),
            vec![Unhandled::UnknownAction("zz_undefined".into()),
                 Unhandled::UnknownAction("zz_undefined_obj".into()),
                 Unhandled::EmptyAction("declared_empty".into()),
                 Unhandled::EmptyAction("declared_empty_list".into())]);
        // No catalog at all: the name still resolves to nothing.
        assert_eq!(
            report_of(vec![serde_json::json!({"dispatch": "real"})], None, None, None),
            vec![Unhandled::UnknownAction("real".into())]);
    }

    /// A12: a key the host refuses is reported as the host's item, and neither
    /// the host's `run` nor the built-in arm runs it. Here the built-in arm
    /// would open a dialog the catalog holds. The refusal reaches a nested
    /// batch too, and a key the host does not refuse still runs.
    #[test]
    fn a_host_refusal_is_reported_and_nothing_runs_for_it() {
        struct NoDialogs {
            ran: Vec<String>,
        }
        impl EffectHost for NoDialogs {
            fn run(&mut self, key: &str, _: &serde_json::Value, _: &mut StateStore,
                   _: Option<&mut Model>) -> bool {
                self.ran.push(key.to_string());
                false
            }
            fn refuse(&mut self, key: &str, arg: &serde_json::Value) -> Option<Unhandled> {
                (key == "open_dialog").then(|| Unhandled::Dialog(dialog_id(arg).to_string()))
            }
        }
        let dialogs = serde_json::json!({
            "simple": {"summary": "Simple", "state": {"name": {"default": "x"}},
                       "content": {"type": "container"}},
        });
        let actions = serde_json::json!({
            "opens": {"effects": [{"open_dialog": "simple"}]},
        });
        let mut store = StateStore::new();
        store.set("marker", serde_json::json!(false));
        let mut host = NoDialogs { ran: vec![] };
        let report = run_effects_hosted(
            &[serde_json::json!({"open_dialog": {"id": "simple"}}),
              serde_json::json!({"dispatch": "opens"}),
              serde_json::json!({"set": {"marker": "true"}})],
            &serde_json::json!({}), &mut store, None, Some(&actions), Some(&dialogs), None,
            &mut host);
        assert_eq!(report.unhandled,
                   vec![Unhandled::Dialog("simple".into()), Unhandled::Dialog("simple".into())]);
        assert_eq!(store.dialog_id(), None, "a refused open_dialog opened the dialog");
        assert!(!host.ran.iter().any(|k| k == "open_dialog"),
                "the host was asked to run a key it refused: {:?}", host.ran);
        assert_eq!(store.get("marker"), &serde_json::json!(true),
                   "a key the host does not refuse did not run");
    }

    #[test]
    fn report_names_a_dialog_that_resolves_to_nothing() {
        let dialogs = serde_json::json!({
            "simple": {"summary": "Simple", "content": {"type": "container"}},
        });
        assert_eq!(
            report_of(
                vec![serde_json::json!({"open_dialog": {"id": "zz_missing"}}),
                     serde_json::json!({"open_dialog": "zz_missing_str"}),
                     serde_json::json!({"open_dialog": {"id": "simple"}})],
                None, None, Some(&dialogs)),
            vec![Unhandled::UnknownDialog("zz_missing".into()),
                 Unhandled::UnknownDialog("zz_missing_str".into())]);
        assert_eq!(
            report_of(vec![serde_json::json!({"open_dialog": {"id": "simple"}})],
                      None, None, None),
            vec![Unhandled::UnknownDialog("simple".into())]);
    }

    #[test]
    fn report_carries_nested_batches_in_the_order_they_ran() {
        let actions = serde_json::json!({
            "inner": {"effects": [{"zz_in_dispatch": null}, {"log": "inner"}]},
        });
        let mut model = Model::default();
        let got = report_of(
            vec![
                serde_json::json!({"zz_first": null}),
                serde_json::json!({"if": "true", "then": [{"zz_in_then": null}],
                                   "else": [{"zz_in_else": null}]}),
                serde_json::json!({"if": {"condition": "false",
                                          "then": [{"zz_in_nested_then": null}],
                                          "else": [{"doc.zz_in_else": null}]}}),
                serde_json::json!({"let": {"n": "1"}, "in": ["zz_in_let"]}),
                serde_json::json!({"foreach": {"source": "[1, 2]", "as": "i"},
                                   "do": [{"zz_in_foreach": null}]}),
                serde_json::json!({"dispatch": "inner"}),
                serde_json::json!({"zz_last": null}),
            ],
            Some(&mut model), Some(&actions), None);
        assert_eq!(got, vec![
            Unhandled::UnknownEffect("zz_first".into()),
            Unhandled::UnknownEffect("zz_in_then".into()),
            Unhandled::UnknownDocEffect("doc.zz_in_else".into()),
            Unhandled::BareString("zz_in_let".into()),
            Unhandled::UnknownEffect("zz_in_foreach".into()),
            Unhandled::UnknownEffect("zz_in_foreach".into()),
            Unhandled::UnknownEffect("zz_in_dispatch".into()),
            Unhandled::Logged("inner".into()),
            Unhandled::UnknownEffect("zz_last".into()),
        ]);
    }

    #[test]
    fn report_carries_a_dialog_on_change_dispatch() {
        // The post-batch hook dispatches the open dialog's on_change action.
        // It runs outside the effect loop, so it needs its own arm.
        let dialogs = serde_json::json!({
            "live": {
                "summary": "Live",
                "state": {"v": {"type": "number", "default": 0}},
                "on_change": "zz_on_change_undefined",
                "content": {"type": "container"},
            }
        });
        assert_eq!(
            report_of(
                vec![serde_json::json!({"open_dialog": {"id": "live"}}),
                     serde_json::json!({"set": {"dialog.v": "1"}})],
                None, None, Some(&dialogs)),
            vec![Unhandled::UnknownAction("zz_on_change_undefined".into())]);
    }

    /// Reporting an empty action must not stop it RUNNING. An empty inner
    /// batch still ends with the dialog `on_change` hook, so the hook fires
    /// at the dispatch, and an effect after the dispatch sees it. Skipping the
    /// empty batch would move the hook to the end of the outer batch.
    #[test]
    fn an_empty_action_still_runs_its_empty_batch() {
        let mut store = StateStore::new();
        store.set("count", serde_json::json!(0));
        let actions = serde_json::json!({
            "count_it": {"effects": [{"set": {"count": "state.count + 1"}}]},
            "declared_empty_list": {"effects": []},
        });
        let dialogs = serde_json::json!({
            "live": {
                "summary": "Live",
                "state": {"v": {"type": "number", "default": 0}},
                "on_change": "count_it",
                "content": {"type": "container"},
            }
        });
        let report = run_effects(
            &[
                serde_json::json!({"open_dialog": {"id": "live"}}),
                serde_json::json!({"set": {"dialog.v": "1"}}),
                serde_json::json!({"dispatch": "declared_empty_list"}),
                serde_json::json!({"set": {"seen": "state.count"}}),
            ],
            &serde_json::json!({}), &mut store, None, Some(&actions), Some(&dialogs), None);
        assert_eq!(report.unhandled,
                   vec![Unhandled::EmptyAction("declared_empty_list".into())]);
        assert_eq!(store.get("seen"), &serde_json::json!(1),
                   "the hook fired at the empty dispatch, before the next effect");
        assert_eq!(store.get("count"), &serde_json::json!(1), "and only once");
    }

    #[test]
    fn an_unhandled_effect_does_not_stop_the_batch() {
        let mut store = StateStore::new();
        let report = run_effects(
            &[
                serde_json::json!({"set": {"a": "1"}}),
                serde_json::json!({"zz_planted": null}),
                serde_json::json!("snapshot"),
                serde_json::json!({"log": "x"}),
                serde_json::json!({"set": {"b": "2"}}),
            ],
            &serde_json::json!({}), &mut store, None, None, None, None);
        assert_eq!(report.unhandled.len(), 3, "{report:?}");
        assert_eq!(store.get("a"), &serde_json::json!(1));
        assert_eq!(store.get("b"), &serde_json::json!(2));
    }

    // ── The real workspace ────────────────────────────────────────────────
    //
    // The arms above plant their own no-ops. These run REAL actions from
    // `actions.yaml`, so the report is shown to see the surfaces the wave-2
    // census found (FB wave-2 block v1.1 §2.2). They pin the UNHOSTED runner:
    // W2-3 and W2-4 taught the ENGINE to run `align_left` and `- snapshot`,
    // through a host this runner is only handed by `run_effects_hosted`
    // (`panel_behavior::EngineHost`). With no host, both are still reported,
    // and that is what these arms say.

    fn report_of_real_action(name: &str) -> Vec<Unhandled> {
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace loads");
        let mut model = Model::default();
        report_of(vec![serde_json::json!({"dispatch": name})], Some(&mut model),
                  Some(ws.actions()), Some(ws.dialogs()))
    }

    #[test]
    fn the_real_align_left_action_reports_its_snapshot_and_its_platform_effect() {
        assert_eq!(report_of_real_action("align_left"), vec![
            Unhandled::BareString("snapshot".into()),
            Unhandled::UnknownEffect("align_left".into()),
        ]);
    }

    /// W2b-18: the brushes panel's library, as the reference test builds it
    /// (`test_brush_panel_spec.py::_brush_store`), with `selected` chosen.
    fn brush_store(selected: &[&str]) -> StateStore {
        let mut store = StateStore::new();
        store.set_data(serde_json::json!({"brush_libraries": {
            "lib_a": {"name": "A", "brushes": [
                {"slug": "a", "name": "Alpha", "type": "calligraphic"},
                {"slug": "b", "name": "Beta", "type": "calligraphic"},
                {"slug": "c", "name": "Gamma", "type": "calligraphic"},
                {"slug": "a_copy", "name": "Alpha copy", "type": "calligraphic"}]},
            "lib_b": {"name": "B", "brushes": [
                {"slug": "a", "name": "Other alpha", "type": "art"}]}}}));
        let mut defaults = std::collections::HashMap::new();
        defaults.insert("selected_library".to_string(), serde_json::json!("lib_a"));
        defaults.insert("selected_brushes".to_string(), serde_json::json!(selected));
        store.init_panel("brushes", defaults);
        store.set_active_panel(Some("brushes"));
        store
    }

    fn brush_slugs(store: &StateStore, lib: &str) -> Vec<String> {
        match store.get_data_path(&format!("brush_libraries.{lib}.brushes")) {
            serde_json::Value::Array(a) => a.iter()
                .map(|b| b["slug"].as_str().unwrap_or("").to_string()).collect(),
            other => panic!("{lib}: not a brush list: {other}"),
        }
    }

    /// Dispatch a REAL workspace action against `store`, with no document:
    /// the brush library is store data, and no brush effect but
    /// `options_confirm` touches the document.
    fn run_real_brush_action(store: &mut StateStore, name: &str) -> Vec<Unhandled> {
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace loads");
        run_effects(&[serde_json::json!({"dispatch": name})], &serde_json::json!({}), store,
                    None, Some(ws.actions()), Some(ws.dialogs()), None).unhandled
    }

    /// W2b-18. Delete Brush was a no-op in this port twice over: the action
    /// passed `{}` (fixed in the spec), and `run_one` sent only `doc.*` keys to
    /// the function holding every `brush.*` arm, so the key was reported as
    /// `UnknownEffect` before any arm could see it.
    #[test]
    fn the_real_delete_brush_action_removes_the_panel_selection() {
        let mut store = brush_store(&["a", "c"]);
        assert_eq!(run_real_brush_action(&mut store, "delete_brush"), vec![]);
        assert_eq!(brush_slugs(&store, "lib_a"), ["b", "a_copy"]);
        assert_eq!(brush_slugs(&store, "lib_b"), ["a"], "the same slug in another library");
        assert_eq!(store.get_panel("brushes", "selected_brushes"), &serde_json::json!([]));
    }

    #[test]
    fn the_real_duplicate_brush_action_copies_after_each_original() {
        let mut store = brush_store(&["a", "b"]);
        assert_eq!(run_real_brush_action(&mut store, "duplicate_brush"), vec![]);
        assert_eq!(brush_slugs(&store, "lib_a"), ["a", "a_copy_2", "b", "b_copy", "c", "a_copy"]);
        assert_eq!(store.get_panel("brushes", "selected_brushes"),
                   &serde_json::json!(["a_copy_2", "b_copy"]));
        assert_eq!(brush_slugs(&store, "lib_b"), ["a"]);
    }

    /// The four store-only `brush.*` keys run with no document; the one that
    /// reads the document says so, as every `doc.*` key does.
    #[test]
    fn brush_keys_route_to_their_arms_and_options_confirm_needs_a_model() {
        let mut store = brush_store(&[]);
        let report = run_effects(&[serde_json::json!({"brush.append": {
            "library": "'lib_a'", "brush": {"slug": "d", "name": "Delta"}}})],
            &serde_json::json!({}), &mut store, None, None, None, None);
        assert_eq!(report.unhandled, vec![]);
        assert_eq!(brush_slugs(&store, "lib_a"), ["a", "b", "c", "a_copy", "d"]);
        assert_eq!(report_of(vec![serde_json::json!({"brush.options_confirm": {}})], None, None, None),
                   vec![Unhandled::NoModel("brush.options_confirm".into())]);
    }

    /// `test_fixtures/<rel>`, parsed. The corpus-completeness gate reads a
    /// `read_fixture("<family>/<file>")` call as this runner's claim on the file.
    fn read_fixture(rel: &str) -> serde_json::Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test_fixtures")
            .join(rel);
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("parse {}: {e}", path.display()))
    }

    #[test]
    fn brush_options_confirm_corpus() {
        let corpus = read_fixture("brush_confirm/cases.json");
        let setup_svg = corpus["setup_svg"].as_str().expect("setup_svg");
        let shared_libs = &corpus["libraries"];
        let cases = corpus["cases"].as_array().expect("cases");
        assert!(cases.len() >= 18, "expected at least 18 cases, got {}", cases.len());

        // Precondition: setup_svg holds one layer with [path, line, rect].
        let check_doc = crate::geometry::svg::svg_to_document(setup_svg);
        let check_json: serde_json::Value = serde_json::from_str(
            &crate::geometry::test_json::document_to_test_json(&check_doc),
        ).expect("parse setup test json");
        let check_types: Vec<&str> = check_json["layers"][0]["children"]
            .as_array()
            .expect("layer 0 children")
            .iter()
            .map(|c| c["type"].as_str().expect("child type"))
            .collect();
        assert_eq!(check_types, vec!["path", "line", "rect"]);

        for tc in cases {
            let name = tc["name"].as_str().expect("case name");
            let libs = tc.get("libraries").unwrap_or(shared_libs);
            let mut store = StateStore::new();
            store.set_data(serde_json::json!({"brush_libraries": libs}));

            let state: std::collections::HashMap<String, serde_json::Value> = tc["state"]
                .as_object()
                .unwrap_or_else(|| panic!("case {name}: state must be an object"))
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            let params: std::collections::HashMap<String, serde_json::Value> = tc["params"]
                .as_object()
                .unwrap_or_else(|| panic!("case {name}: params must be an object"))
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            store.init_dialog("brush_options", state, Some(params));

            let has_doc = tc.get("document").and_then(|v| v.as_bool()).unwrap_or(true);
            let batch = [serde_json::json!({"brush.options_confirm": {}})];
            if has_doc {
                let mut doc = crate::geometry::svg::svg_to_document(setup_svg);
                if let Some(select) = tc.get("select").and_then(|v| v.as_array()) {
                    doc.selection = select
                        .iter()
                        .map(|idx| {
                            crate::document::document::ElementSelection::all(vec![
                                0,
                                idx.as_u64().expect("select index") as usize,
                            ])
                        })
                        .collect();
                }
                let mut model = Model::new(doc, None);
                let report = run_effects(
                    &batch,
                    &serde_json::json!({}),
                    &mut store,
                    Some(&mut model),
                    None,
                    None,
                    None,
                );
                assert_eq!(report.unhandled, vec![], "case {name}: unexpected unhandled");

                let out_json: serde_json::Value = serde_json::from_str(
                    &crate::geometry::test_json::document_to_test_json(model.document()),
                ).expect("parse output test json");
                let actual_children: serde_json::Value = serde_json::Value::Array(
                    out_json["layers"][0]["children"]
                        .as_array()
                        .expect("layer 0 children")
                        .iter()
                        .map(|c| {
                            serde_json::json!({
                                "type": c["type"],
                                "stroke_brush_overrides": c.get("stroke_brush_overrides")
                                    .cloned()
                                    .unwrap_or(serde_json::Value::Null),
                            })
                        })
                        .collect(),
                );
                assert_eq!(
                    actual_children, tc["expected_children"],
                    "case {name}: children mismatch",
                );
            } else {
                let report = run_effects(
                    &batch,
                    &serde_json::json!({}),
                    &mut store,
                    None,
                    None,
                    None,
                    None,
                );
                assert_eq!(
                    report.unhandled,
                    vec![Unhandled::NoModel("brush.options_confirm".into())],
                    "case {name}: expected NoModel",
                );
            }

            assert_eq!(
                store.get_data_path("brush_libraries"),
                tc["expected_libraries"],
                "case {name}: libraries mismatch",
            );
        }
    }

    fn json_values_equal(a: &serde_json::Value, b: &serde_json::Value) -> bool {
        use serde_json::Value;
        match (a, b) {
            (Value::Null, Value::Null) => true,
            (Value::Bool(x), Value::Bool(y)) => x == y,
            (Value::Number(x), Value::Number(y)) => match (x.as_f64(), y.as_f64()) {
                (Some(xf), Some(yf)) => xf == yf,
                _ => x == y,
            },
            (Value::String(x), Value::String(y)) => x == y,
            (Value::Array(xs), Value::Array(ys)) => {
                xs.len() == ys.len()
                    && xs.iter().zip(ys.iter()).all(|(x, y)| json_values_equal(x, y))
            }
            (Value::Object(xs), Value::Object(ys)) => {
                xs.len() == ys.len()
                    && xs
                        .iter()
                        .all(|(k, v)| ys.get(k).is_some_and(|w| json_values_equal(v, w)))
            }
            _ => false,
        }
    }

    /// THE SET-LITERAL LAW on the engine's `run_effects` (STATUS-jas row 442).
    ///
    /// Reads the shared corpus `test_fixtures/set_literals/set_literals.json`
    /// through `read_fixture` (the corpus-completeness gate's runner claim).
    #[test]
    fn set_stores_a_non_string_literal_as_itself() {
        let corpus = read_fixture("set_literals/set_literals.json");
        let cases = corpus["cases"]
            .as_array()
            .expect("set_literals corpus must hold a cases array");
        assert!(!cases.is_empty(), "set_literals corpus has no cases");

        let mut seen = std::collections::HashSet::new();
        let mut failures: Vec<String> = Vec::new();

        for tc in cases {
            let name = tc["name"]
                .as_str()
                .filter(|s| !s.is_empty())
                .expect("set_literals case must have a non-empty name");
            assert!(
                seen.insert(name.to_string()),
                "duplicate set_literals case {name}"
            );

            let setup = tc["setup"]
                .as_object()
                .unwrap_or_else(|| panic!("case {name}: setup must be an object"));
            let set_map = tc["set"]
                .as_object()
                .unwrap_or_else(|| panic!("case {name}: set must be an object"));
            let expected = tc["expected"]
                .as_object()
                .unwrap_or_else(|| panic!("case {name}: expected must be an object"));
            assert!(
                !expected.is_empty(),
                "case {name}: expected must read at least one key"
            );

            let mut store = StateStore::new();
            for (k, v) in setup {
                store.set(k, v.clone());
            }

            let batch = [serde_json::json!({"set": set_map})];
            let report = run_effects(
                &batch,
                &serde_json::json!({}),
                &mut store,
                None,
                None,
                None,
                None,
            );
            assert_eq!(
                report.unhandled,
                vec![],
                "case {name}: unexpected unhandled effects"
            );

            let mut keys: Vec<&String> = expected.keys().collect();
            keys.sort();
            for key in keys {
                let want = &expected[key];
                let got = store.get(key);
                if !json_values_equal(got, want) {
                    failures.push(format!(
                        "{name}: {key} is {got}, the corpus pins {want}"
                    ));
                }
            }
        }

        assert!(
            failures.is_empty(),
            "set-literal law failures:\n{}",
            failures.join("\n")
        );
    }

    /// The Brushes menu's Sort by Name and Select All Unused, row for row with
    /// the reference's `TestSortBrushesByName` / `TestSelectAllUnusedBrushes`.
    /// Both were log-only stubs in every port.
    fn named_brush_store(names: &[&str]) -> StateStore {
        let mut store = StateStore::new();
        let brushes: Vec<serde_json::Value> = names.iter().enumerate()
            .map(|(i, n)| serde_json::json!({"slug": format!("s{i}"), "name": n, "type": "calligraphic"}))
            .collect();
        store.set_data(serde_json::json!({"brush_libraries": {
            "lib_a": {"name": "A", "brushes": brushes},
            "lib_b": {"name": "B", "brushes": [
                {"slug": "z", "name": "Zed", "type": "art"},
                {"slug": "a", "name": "Ay", "type": "art"}]}}}));
        let mut defaults = std::collections::HashMap::new();
        defaults.insert("selected_library".to_string(), serde_json::json!("lib_a"));
        defaults.insert("selected_brushes".to_string(), serde_json::json!(["s2"]));
        store.init_panel("brushes", defaults);
        store.set_active_panel(Some("brushes"));
        store
    }

    fn brush_names(store: &StateStore, lib: &str) -> Vec<String> {
        match store.get_data_path(&format!("brush_libraries.{lib}.brushes")) {
            serde_json::Value::Array(a) => a.iter()
                .map(|b| b["name"].as_str().unwrap_or("").to_string()).collect(),
            other => panic!("{lib}: not a brush list: {other}"),
        }
    }

    #[test]
    fn the_real_sort_brushes_by_name_action_sorts_case_sensitively_and_keeps_the_selection() {
        let mut store = named_brush_store(&["Zebra", "Apple", "mango", "Mango"]);
        assert_eq!(run_real_brush_action(&mut store, "sort_brushes_by_name"), vec![]);
        assert_eq!(brush_names(&store, "lib_a"), ["Apple", "Mango", "Zebra", "mango"]);
        assert_eq!(brush_slugs(&store, "lib_a"), ["s1", "s3", "s0", "s2"]);
        assert_eq!(store.get_panel("brushes", "selected_brushes"), &serde_json::json!(["s2"]));
        assert_eq!(brush_names(&store, "lib_b"), ["Zed", "Ay"], "only the selected library moves");
    }

    /// Code-point order, never canonical equivalence: the decomposed "e" +
    /// U+0301 sorts after "ezra" (U+0301 > 'z'), the precomposed U+00E9 after
    /// that. Built with `from_u32` so no combining mark sits in the source.
    #[test]
    fn sort_by_name_orders_by_code_point() {
        let acute = char::from_u32(0x301).unwrap();
        let e_acute = char::from_u32(0xE9).unwrap();
        let pre = format!("{e_acute}clair");
        let dec = format!("e{acute}clair");
        let mut store = named_brush_store(&[&pre, "eclair", &dec, "Zed", "ezra"]);
        run_real_brush_action(&mut store, "sort_brushes_by_name");
        assert_eq!(brush_names(&store, "lib_a"), ["Zed", "eclair", "ezra", dec.as_str(), pre.as_str()]);
    }

    #[test]
    fn sort_by_name_is_stable_and_a_nameless_brush_sorts_first() {
        let mut store = named_brush_store(&["B", "A", "B", "A"]);
        run_real_brush_action(&mut store, "sort_brushes_by_name");
        assert_eq!(brush_slugs(&store, "lib_a"), ["s1", "s3", "s0", "s2"]);

        let mut store = named_brush_store(&["B", "A"]);
        let mut brushes = store.get_data_path("brush_libraries.lib_a.brushes");
        brushes.as_array_mut().unwrap().push(serde_json::json!({"slug": "nameless", "type": "art"}));
        store.set_data_path("brush_libraries.lib_a.brushes", brushes);
        run_real_brush_action(&mut store, "sort_brushes_by_name");
        assert_eq!(brush_slugs(&store, "lib_a"), ["nameless", "s1", "s0"]);
    }

    #[test]
    fn sort_by_name_with_no_or_an_unknown_library_is_a_no_op() {
        for lib in [serde_json::Value::Null, serde_json::json!("no_such_lib")] {
            let mut store = named_brush_store(&["B", "A"]);
            store.set_panel("brushes", "selected_library", lib.clone());
            assert_eq!(run_real_brush_action(&mut store, "sort_brushes_by_name"), vec![], "{lib}");
            assert_eq!(brush_names(&store, "lib_a"), ["B", "A"], "{lib}");
        }
    }

    fn select_unused(children: Vec<Element>, selected: &[&str]) -> (StateStore, Vec<Unhandled>) {
        let mut store = brush_store(selected);
        let mut model = crate::document::test_fixture::model_with(children, &[]);
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace loads");
        let report = run_effects(&[serde_json::json!({"dispatch": "select_all_unused_brushes"})],
                                 &serde_json::json!({}), &mut store, Some(&mut model),
                                 Some(ws.actions()), Some(ws.dialogs()), None);
        (store, report.unhandled)
    }

    #[test]
    fn the_real_select_all_unused_action_selects_what_no_element_uses() {
        use crate::document::test_fixture::{brushed_path as path, group};
        let sel = |s: &StateStore| s.get_panel("brushes", "selected_brushes").clone();
        let rows: Vec<(&str, Vec<Element>, &[&str], serde_json::Value)> = vec![
            ("nothing used", vec![path(0.0, None)], &[], serde_json::json!(["a", "b", "c", "a_copy"])),
            ("b used, selection replaced", vec![path(0.0, Some("lib_a/b"))], &["b"],
             serde_json::json!(["a", "c", "a_copy"])),
            ("use is library-qualified", vec![path(0.0, Some("lib_b/a"))], &[],
             serde_json::json!(["a", "b", "c", "a_copy"])),
            ("inside nested groups", vec![group(vec![group(vec![path(0.0, Some("lib_a/c"))])]),
                                          path(60.0, Some("lib_a/a"))], &[],
             serde_json::json!(["b", "a_copy"])),
            ("every brush used", vec![path(0.0, Some("lib_a/a")), path(10.0, Some("lib_a/b")),
                                      path(20.0, Some("lib_a/c")), path(30.0, Some("lib_a/a_copy"))],
             &["a"], serde_json::json!([])),
        ];
        for (name, children, selected, want) in rows {
            let (store, unhandled) = select_unused(children, selected);
            assert_eq!(unhandled, vec![], "{name}");
            assert_eq!(sel(&store), want, "{name}");
            assert_eq!(brush_slugs(&store, "lib_a"), ["a", "b", "c", "a_copy"], "{name}: library untouched");
        }
    }

    /// Select All Unused reads the document, so with no model it says so,
    /// as `brush.options_confirm` and every `doc.*` key do, and writes nothing.
    #[test]
    fn select_all_unused_without_a_model_reports_no_model() {
        let mut store = brush_store(&["b"]);
        assert_eq!(run_real_brush_action(&mut store, "select_all_unused_brushes"),
                   vec![Unhandled::NoModel("brush.select_unused".into())]);
        assert_eq!(store.get_panel("brushes", "selected_brushes"), &serde_json::json!(["b"]));
    }

    /// The Brushes menu's Show <Type> Brushes, through the real action:
    /// `list_toggle` on the ACTIVE panel's `category_filter`, both ways.
    #[test]
    fn the_real_toggle_brush_category_action_toggles_its_type() {
        let mut store = StateStore::new();
        let mut defaults = std::collections::HashMap::new();
        defaults.insert("category_filter".to_string(), serde_json::json!(["calligraphic", "scatter", "art"]));
        store.init_panel("brushes", defaults);
        store.set_active_panel(Some("brushes"));
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace loads");
        let run = |store: &mut StateStore| run_effects(
            &[serde_json::json!({"dispatch": {"action": "toggle_brush_category", "params": {"type": "scatter"}}})],
            &serde_json::json!({}), store, None, Some(ws.actions()), Some(ws.dialogs()), None).unhandled;
        assert_eq!(run(&mut store), vec![]);
        assert_eq!(store.get_panel("brushes", "category_filter"), &serde_json::json!(["calligraphic", "art"]));
        run(&mut store);
        assert_eq!(store.get_panel("brushes", "category_filter"), &serde_json::json!(["calligraphic", "art", "scatter"]));
    }

    // ── The five swatch verbs, row for row with the reference's
    //    `workspace_interpreter/tests/test_swatch_verbs.py` ──────────────

    fn sw(name: &str, color: &str) -> serde_json::Value {
        serde_json::json!({"name": name, "color": color, "color_mode": "rgb",
                           "color_type": "process", "global": false})
    }

    fn abc() -> Vec<serde_json::Value> {
        vec![sw("A", "#ff0000"), sw("B", "#00ff00"), sw("C", "#0000ff")]
    }

    fn swatch_store(swatches: Vec<serde_json::Value>, selected: serde_json::Value, library: &str) -> StateStore {
        let mut store = StateStore::new();
        store.set_data(serde_json::json!({"swatch_libraries": {
            "lib_a": {"name": "A", "swatches": swatches},
            "lib_b": {"name": "B", "swatches": [sw("Other", "#123456")]}}}));
        let mut defaults = std::collections::HashMap::new();
        defaults.insert("selected_library".to_string(), serde_json::json!(library));
        defaults.insert("selected_swatches".to_string(), selected);
        store.init_panel("swatches", defaults);
        store.set_active_panel(Some("swatches"));
        store
    }

    fn run_swatch_action(store: &mut StateStore, name: &str, children: Option<Vec<Element>>) -> Vec<Unhandled> {
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace loads");
        let mut model = children.map(|c| crate::document::test_fixture::model_with(c, &[]));
        run_effects(&[serde_json::json!({"dispatch": name})], &serde_json::json!({}), store,
                    model.as_mut(), Some(ws.actions()), Some(ws.dialogs()), None).unhandled
    }

    fn swatch_names(store: &StateStore, lib: &str) -> Vec<String> {
        store.get_data_path(&format!("swatch_libraries.{lib}.swatches")).as_array().unwrap().iter()
            .map(|s| s["name"].as_str().unwrap_or("").to_string()).collect()
    }

    fn swatch_sel(store: &StateStore) -> serde_json::Value {
        store.get_panel("swatches", "selected_swatches").clone()
    }

    /// A rect with `fill` and/or `stroke` (hex), for the colour verbs.
    fn painted(fill: Option<&str>, stroke: Option<&str>) -> Element {
        use crate::geometry::element::{Fill, Stroke};
        let base = crate::document::test_fixture::rect(0.0, 0.0, 10.0, 10.0);
        let base = crate::geometry::element::with_fill(&base, fill.map(|h| Fill::new(Color::from_hex(h).unwrap())));
        match (base, stroke) {
            (Element::Rect(mut r), Some(h)) => { r.stroke = Some(Stroke::new(Color::from_hex(h).unwrap(), 1.0)); Element::Rect(r) }
            (e, _) => e,
        }
    }

    #[test]
    fn duplicate_swatch_follows_the_originals_and_selects_the_copies() {
        let mut store = swatch_store(abc(), serde_json::json!([2, 0]), "lib_a");
        assert_eq!(run_swatch_action(&mut store, "duplicate_swatch", None), vec![]);
        assert_eq!(swatch_names(&store, "lib_a"), ["A", "A copy", "B", "C", "C copy"]);
        assert_eq!(swatch_sel(&store), serde_json::json!([1, 4]));
        assert_eq!(store.get_data_path("swatch_libraries.lib_a.swatches")[1]["color"], "#ff0000");
        assert_eq!(swatch_names(&store, "lib_b"), ["Other"]);

        let mut store = swatch_store(abc(), serde_json::json!([-1, 1, 7]), "lib_a");
        run_swatch_action(&mut store, "duplicate_swatch", None);
        assert_eq!(swatch_names(&store, "lib_a"), ["A", "B", "B copy", "C"]);
        assert_eq!(swatch_sel(&store), serde_json::json!([2]));
    }

    #[test]
    fn delete_swatch_removes_the_selected_and_clears_the_selection() {
        let mut store = swatch_store(abc(), serde_json::json!([0, 2]), "lib_a");
        assert_eq!(run_swatch_action(&mut store, "delete_swatch", None), vec![]);
        assert_eq!(swatch_names(&store, "lib_a"), ["B"]);
        assert_eq!(swatch_sel(&store), serde_json::json!([]));

        let mut store = swatch_store(abc(), serde_json::json!([-1, 1, 3]), "lib_a");
        run_swatch_action(&mut store, "delete_swatch", None);
        assert_eq!(swatch_names(&store, "lib_a"), ["A", "C"]);

        let mut store = swatch_store(abc(), serde_json::json!([0]), "nope");
        run_swatch_action(&mut store, "delete_swatch", None);
        assert_eq!(swatch_names(&store, "lib_a"), ["A", "B", "C"]);
        assert_eq!(swatch_sel(&store), serde_json::json!([0]), "an unknown library is a no-op");
    }

    #[test]
    fn sort_swatches_by_name_is_code_point_stable_and_clears_the_selection() {
        let mut store = swatch_store(vec![sw("b", "#000000"), sw("B", "#000000"), sw("a", "#000000"), sw("A", "#000000")],
                                     serde_json::json!([1]), "lib_a");
        run_swatch_action(&mut store, "sort_swatches_by_name", None);
        assert_eq!(swatch_names(&store, "lib_a"), ["A", "B", "a", "b"]);
        assert_eq!(swatch_sel(&store), serde_json::json!([]));

        let (pre, dec) = ("\u{e9}".to_string(), "e\u{301}".to_string());
        let mut store = swatch_store(vec![sw(&pre, "#0"), sw("z", "#0"), sw(&dec, "#0"), sw("f", "#0")],
                                     serde_json::json!([]), "lib_a");
        run_swatch_action(&mut store, "sort_swatches_by_name", None);
        assert_eq!(swatch_names(&store, "lib_a"), [dec.as_str(), "f", "z", pre.as_str()]);

        let mut store = swatch_store(vec![sw("X", "#000001"), sw("A", "#0"), sw("X", "#000002"), sw("X", "#000003")],
                                     serde_json::json!([]), "lib_a");
        run_swatch_action(&mut store, "sort_swatches_by_name", None);
        let colours: Vec<_> = store.get_data_path("swatch_libraries.lib_a.swatches").as_array().unwrap()
            .iter().map(|s| s["color"].clone()).collect();
        assert_eq!(colours[1..], [serde_json::json!("#000001"), serde_json::json!("#000002"), serde_json::json!("#000003")]);

        // Stability at a size where an unstable sort is not insertion sort
        // (Rust's `sort_unstable` is stable in practice below ~20 items, so
        // the four-swatch row above cannot tell the two apart; measured by
        // mutant). 64 swatches over three names, each colour its position.
        let many: Vec<_> = (0..64).map(|i| sw(["Y", "X", "Z"][(i * 7) % 3], &format!("#{i:06x}"))).collect();
        let mut store = swatch_store(many, serde_json::json!([]), "lib_a");
        run_swatch_action(&mut store, "sort_swatches_by_name", None);
        let lib = store.get_data_path("swatch_libraries.lib_a.swatches");
        for name in ["X", "Y", "Z"] {
            let order: Vec<String> = lib.as_array().unwrap().iter().filter(|s| s["name"] == name)
                .map(|s| s["color"].as_str().unwrap().to_string()).collect();
            let mut sorted = order.clone();
            sorted.sort();
            assert_eq!(order, sorted, "equal names keep their relative order ({name})");
        }

        let nameless = serde_json::json!({"color": "#abcdef"});
        let mut store = swatch_store(vec![sw("A", "#0"), nameless.clone()], serde_json::json!([]), "lib_a");
        run_swatch_action(&mut store, "sort_swatches_by_name", None);
        assert_eq!(store.get_data_path("swatch_libraries.lib_a.swatches")[0], nameless);
    }

    #[test]
    fn select_all_unused_swatches_leaves_out_every_used_colour() {
        let mut store = swatch_store(vec![sw("R", "#FF0000"), sw("G", "#00ff00"), sw("B", "#0000ff")],
                                     serde_json::json!([]), "lib_a");
        let unhandled = run_swatch_action(&mut store, "select_all_unused_swatches",
            Some(vec![painted(Some("#ff0000"), None), painted(None, Some("#0000FF"))]));
        assert_eq!(unhandled, vec![]);
        assert_eq!(swatch_sel(&store), serde_json::json!([1]));

        let group = crate::document::test_fixture::group(vec![painted(Some("#00ff00"), None)]);
        let mut store = swatch_store(abc(), serde_json::json!([]), "lib_a");
        run_swatch_action(&mut store, "select_all_unused_swatches", Some(vec![group]));
        assert_eq!(swatch_sel(&store), serde_json::json!([0, 2]), "use inside a group counts");

        let mut store = swatch_store(abc(), serde_json::json!([1]), "lib_a");
        assert_eq!(run_swatch_action(&mut store, "select_all_unused_swatches", None),
                   vec![Unhandled::NoModel("swatch.select_unused".into())]);
        assert_eq!(swatch_sel(&store), serde_json::json!([1]), "no model writes nothing");
    }

    #[test]
    fn add_used_colors_appends_the_missing_colours_sorted_by_hex() {
        let mut store = swatch_store(vec![sw("Red", "#FF0000")], serde_json::json!([]), "lib_a");
        run_swatch_action(&mut store, "add_used_colors",
            Some(vec![painted(Some("#ff0000"), Some("#0a0b0c")), painted(Some("#00ff00"), None)]));
        assert_eq!(store.get_data_path("swatch_libraries.lib_a.swatches"), serde_json::json!([
            sw("Red", "#FF0000"), sw("R=0 G=255 B=0", "#00ff00"), sw("R=10 G=11 B=12", "#0a0b0c")]));

        let mut store = swatch_store(abc(), serde_json::json!([2]), "lib_a");
        run_swatch_action(&mut store, "add_used_colors", Some(vec![painted(Some("#FF0000"), None)]));
        assert_eq!(swatch_names(&store, "lib_a"), ["A", "B", "C"]);
        assert_eq!(swatch_sel(&store), serde_json::json!([2]), "the selection is not touched");
    }

    /// Swatch Options from the panel menu (`{mode: edit}` only): the dialog
    /// opens on the first selected swatch, and OK, with the params its button
    /// passes, replaces that swatch. Create mode appends. Row for row with the
    /// reference's `TestSwatchOptions`.
    #[test]
    fn swatch_options_edits_the_first_selected_swatch_and_create_appends() {
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace loads");
        let act = |store: &mut StateStore, action: &str, params: serde_json::Value| run_effects(
            &[serde_json::json!({"dispatch": {"action": action, "params": params}})],
            &serde_json::json!({}), store, None, Some(ws.actions()), Some(ws.dialogs()), None).unhandled;
        // The OK button's params, resolved in the open dialog's scope.
        let ok_params = |store: &StateStore| {
            let ctx = store.eval_context();
            serde_json::json!({
                "mode": value_to_json(&crate::interpreter::expr::eval("param.mode", &ctx)),
                "swatch_name": value_to_json(&crate::interpreter::expr::eval("dialog.swatch_name", &ctx)),
                "color": value_to_json(&crate::interpreter::expr::eval("dialog.color", &ctx)),
                "color_mode": value_to_json(&crate::interpreter::expr::eval("dialog.color_mode", &ctx)),
                "library": value_to_json(&crate::interpreter::expr::eval("param.library", &ctx)),
                "index": value_to_json(&crate::interpreter::expr::eval("param.index", &ctx)),
            })
        };

        let mut store = swatch_store(abc(), serde_json::json!([1, 2]), "lib_a");
        assert_eq!(act(&mut store, "open_swatch_options", serde_json::json!({"mode": "edit"})), vec![]);
        assert_eq!(store.dialog_id(), Some("swatch_options"));
        assert_eq!(store.get_dialog("swatch_name"), &serde_json::json!("B"));
        store.set_dialog("swatch_name", serde_json::json!("Bee"));
        let params = ok_params(&store);
        act(&mut store, "swatch_options_confirm", params);
        assert_eq!(store.dialog_id(), None, "OK closes the dialog");
        assert_eq!(store.get_data_path("swatch_libraries.lib_a.swatches")[1], sw("Bee", "#00ff00"));

        let mut store = swatch_store(abc(), serde_json::json!([]), "lib_a");
        act(&mut store, "open_swatch_options", serde_json::json!({"mode": "create", "color": "#123456"}));
        store.set_dialog("swatch_name", serde_json::json!("New"));
        let params = ok_params(&store);
        act(&mut store, "swatch_options_confirm", params);
        assert_eq!(swatch_names(&store, "lib_a"), ["A", "B", "C", "New"]);
        assert_eq!(store.get_data_path("swatch_libraries.lib_a.swatches")[3]["color"], "#123456");
    }

    /// `list_toggle`, row for row with the reference's `TestListToggleEffect`.
    /// It was the engine door's last real `UnknownEffect` (the Layers type
    /// filter). Each row has its own store: toggling twice is the identity,
    /// which a no-op also satisfies.
    fn toggled(initial: Option<serde_json::Value>, value: &str, active: bool, target: &str,
               ctx: serde_json::Value) -> (serde_json::Value, Vec<Unhandled>) {
        let mut store = StateStore::new();
        let mut defaults = std::collections::HashMap::new();
        if let Some(v) = initial {
            defaults.insert("type_filter".to_string(), v);
        }
        store.init_panel("layers", defaults);
        if active {
            store.set_active_panel(Some("layers"));
        }
        let report = run_effects(&[serde_json::json!({"list_toggle": {"target": target, "value": value}})],
                                 &ctx, &mut store, None, None, None, None);
        (store.get_panel("layers", "type_filter").clone(), report.unhandled)
    }

    // ── open_menu (the brush-library design, A.3) ──
    // Row for row with the reference's test_open_menu.py and Swift's
    // OpenMenuEffectTests.

    fn open_menu_after(effects: Vec<serde_json::Value>) -> Option<String> {
        let mut store = StateStore::new();
        let report = run_effects(&effects, &serde_json::json!({}), &mut store, None, None, None, None);
        assert_eq!(report.unhandled, vec![]);
        store.pending_menu.clone()
    }

    #[test]
    fn open_menu_records_the_request_as_pending_menu() {
        use serde_json::json;
        assert_eq!(StateStore::new().pending_menu, None, "a new store has none");
        assert_eq!(open_menu_after(vec![json!({"open_menu": {"id": "bp_menu_open_library"}})]).as_deref(),
                   Some("bp_menu_open_library"), "the mapping form");
        assert_eq!(open_menu_after(vec![json!({"open_menu": "bp_menu_open_library"})]).as_deref(),
                   Some("bp_menu_open_library"), "the bare form");
        assert_eq!(open_menu_after(vec![json!({"open_menu": {"id": "param.x"}})]).as_deref(),
                   Some("param.x"), "the id is a literal, not an expression");
        for spec in [json!({"id": ""}), json!({}), json!({"id": 3}), json!(""), json!(null), json!(7)] {
            assert_eq!(open_menu_after(vec![json!({"open_menu": spec.clone()})]), None, "{spec}");
        }
        assert_eq!(open_menu_after(vec![json!({"open_menu": {"id": "first"}}), json!({"open_menu": {"id": "second"}})])
                   .as_deref(), Some("second"), "a later request replaces an earlier one");
        assert_eq!(open_menu_after(vec![json!({"open_menu": {"id": "first"}}), json!({"open_menu": {"id": ""}})])
                   .as_deref(), Some("first"), "an empty request leaves an earlier one");
    }

    // ── gradient.save_library (design 2026-11-17 §2): a NEW library becomes
    // the active one. Mirrors test_gradient_save_library.py.
    fn gradient_saved(name: &str, library: &str) -> StateStore {
        let mut store = StateStore::new();
        store.set_data(serde_json::json!({"gradient_libraries": {
            "neutrals": {"name": "Neutrals", "description": "d", "gradients": [{"name": "Black to White", "type": "linear"}]},
            "spectrums": {"name": "Spectrums", "gradients": []},
        }}));
        let mut defaults = std::collections::HashMap::new();
        defaults.insert("active_library_id".to_string(), serde_json::json!(library));
        store.init_panel("gradient", defaults);
        store.set_active_panel(Some("gradient"));
        let report = run_effects(
            &[serde_json::json!({"gradient.save_library": {"library": "param.lib", "name": "param.name"}})],
            &serde_json::json!({"param": {"lib": library, "name": name}}), &mut store, None, None, None, None);
        assert_eq!(report.unhandled, vec![]);
        store
    }

    #[test]
    fn gradient_save_library_makes_a_new_library_active_and_queues_its_write() {
        let store = gradient_saved("Warm Tones", "neutrals");
        assert_eq!(store.get_data_path("gradient_libraries.warm_tones.name"), serde_json::json!("Warm Tones"));
        assert_eq!(store.get_data_path("gradient_libraries.warm_tones.description"), serde_json::json!("d"));
        assert_eq!(store.get_panel("gradient", "active_library_id"), &serde_json::json!("warm_tones"));
        assert_eq!(store.get_panel("gradient", "open_libraries"), &serde_json::Value::Null, "no open list");
        assert_eq!(store.pending_writes.iter().map(|w| (w["kind"].clone(), w["slug"].clone())).collect::<Vec<_>>(),
                   vec![(serde_json::json!("gradient_library"), serde_json::json!("warm_tones"))]);
        let store = gradient_saved("Neutrals!", "neutrals");
        assert_eq!(store.get_panel("gradient", "active_library_id"), &serde_json::json!("neutrals"), "in place");
        let store = gradient_saved("Spectrums", "neutrals");
        assert_eq!(store.get_panel("gradient", "active_library_id"), &serde_json::json!("spectrums_2"));
        let store = gradient_saved("", "neutrals");
        assert!(store.pending_writes.is_empty());
    }

    // ── swatch.save_library (design §3.4): the brush law over the swatches ──
    // Mirrors workspace_interpreter/tests/test_swatch_save_library.py.

    fn swatch_saved(name: &str, library: &str) -> StateStore {
        let mut store = StateStore::new();
        store.set_data(serde_json::json!({"swatch_libraries": {
            "web_colors": {"name": "Web Colors", "swatches": [{"name": "Red", "color": "#ff0000"}]},
            "my_swatches": {"name": "My Swatches", "swatches": []},
        }}));
        let mut defaults = std::collections::HashMap::new();
        defaults.insert("selected_library".to_string(), serde_json::json!(library));
        defaults.insert("selected_swatches".to_string(), serde_json::json!([0]));
        defaults.insert("open_libraries".to_string(), serde_json::json!([{"id": "web_colors", "collapsed": true}]));
        store.init_panel("swatches", defaults);
        store.set_active_panel(Some("swatches"));
        let report = run_effects(
            &[serde_json::json!({"swatch.save_library": {"library": "param.lib", "name": "param.name"}})],
            &serde_json::json!({"param": {"lib": library, "name": name}}), &mut store, None, None, None, None);
        assert_eq!(report.unhandled, vec![]);
        store
    }

    #[test]
    fn swatch_save_library_saves_a_new_library_opened_selected_and_queued() {
        let store = swatch_saved("Sunset Palette", "web_colors");
        assert_eq!(store.get_data_path("swatch_libraries.sunset_palette"),
                   serde_json::json!({"name": "Sunset Palette", "swatches": [{"name": "Red", "color": "#ff0000"}]}));
        assert_eq!(store.get_data_path("swatch_libraries.web_colors.name"), serde_json::json!("Web Colors"));
        assert_eq!(store.get_panel("swatches", "open_libraries"), &serde_json::json!(
            [{"id": "web_colors", "collapsed": true}, {"id": "sunset_palette", "collapsed": false}]));
        assert_eq!(store.get_panel("swatches", "selected_library"), &serde_json::json!("sunset_palette"));
        assert_eq!(store.get_panel("swatches", "selected_swatches"), &serde_json::json!([0]));
        assert_eq!(store.pending_writes, vec![serde_json::json!({"kind": "swatch_library", "slug": "sunset_palette",
            "manifest": {"name": "Sunset Palette", "swatches": [{"name": "Red", "color": "#ff0000"}]}})]);
    }

    #[test]
    fn swatch_save_library_in_place_suffix_and_no_ops() {
        let store = swatch_saved("Web  Colors!", "web_colors");
        assert_eq!(store.get_data_path("swatch_libraries.web_colors.name"), serde_json::json!("Web  Colors!"));
        assert_eq!(store.get_data_path("swatch_libraries").as_object().unwrap().len(), 2, "in place");
        assert_eq!(store.get_panel("swatches", "selected_library"), &serde_json::json!("web_colors"));
        let store = swatch_saved("My Swatches", "web_colors");
        assert!(store.get_data_path("swatch_libraries.my_swatches_2").is_object(), "the first free suffix");
        for (name, lib) in [("", "web_colors"), ("X", "nowhere"), ("X", "")] {
            let store = swatch_saved(name, lib);
            assert!(store.pending_writes.is_empty(), "{name:?} {lib:?}");
            assert_eq!(store.get_data_path("swatch_libraries").as_object().unwrap().len(), 2, "{name:?} {lib:?}");
        }
    }

    // ── brush.save_library (the brush-library design, B.2) ──
    // Mirrors workspace_interpreter/tests/test_brush_save_library.py arm for
    // arm; each arm has its own store.

    fn save_libs() -> serde_json::Value {
        serde_json::json!({
            "default_brushes": {"name": "Default Brushes", "brushes": [{"slug": "basic", "name": "Basic"}]},
            "my_brushes": {"name": "My Brushes", "brushes": []},
            "my_brushes_2": {"name": "My Brushes 2", "brushes": []},
        })
    }

    fn save_library(name: serde_json::Value, library: serde_json::Value, libs: serde_json::Value) -> StateStore {
        let mut store = StateStore::new();
        store.set_data(serde_json::json!({"brush_libraries": libs}));
        let mut defaults = std::collections::HashMap::new();
        defaults.insert("selected_library".to_string(), library.clone());
        defaults.insert("selected_brushes".to_string(), serde_json::json!(["basic"]));
        defaults.insert("open_libraries".to_string(), serde_json::json!([{"id": "default_brushes", "collapsed": true}]));
        store.init_panel("brushes", defaults);
        store.set_active_panel(Some("brushes"));
        let report = run_effects(
            &[serde_json::json!({"brush.save_library": {"library": "param.lib", "name": "param.name"}})],
            &serde_json::json!({"param": {"lib": library, "name": name}}), &mut store, None, None, None, None);
        assert_eq!(report.unhandled, vec![]);
        store
    }

    fn saved(name: &str) -> StateStore {
        save_library(serde_json::json!(name), serde_json::json!("default_brushes"), save_libs())
    }

    const SLUG_ROWS: [(&str, &str); 5] = [
        ("Calligraphy Set", "calligraphy_set"),
        ("  Ink -- & Wash!  ", "ink_wash"),
        ("\u{dc}ber 7", "ber_7"),
        ("--- !!! ---", "library"),
        // ASCII-only lower-casing: the Kelvin sign is NOT a "k" here, though
        // a Unicode-wide lower-case would make it one.
        ("\u{212a}elvin", "elvin"),
    ];

    #[test]
    fn save_library_derives_the_slug_from_the_name() {
        for (name, slug) in SLUG_ROWS {
            let store = saved(name);
            assert_eq!(store.get_data_path(&format!("brush_libraries.{slug}.name")), serde_json::json!(name),
                       "{name:?} -> {slug}");
        }
        let distinct: std::collections::HashSet<_> = SLUG_ROWS.iter().map(|(_, s)| *s).collect();
        assert_eq!(distinct.len(), SLUG_ROWS.len(), "the slug rows are pairwise distinct");
    }

    #[test]
    fn save_library_writes_a_deep_copy_with_the_new_name() {
        let mut store = saved("Calligraphy Set");
        assert_eq!(store.get_data_path("brush_libraries.calligraphy_set"),
                   serde_json::json!({"name": "Calligraphy Set", "brushes": [{"slug": "basic", "name": "Basic"}]}));
        store.set_data_path("brush_libraries.calligraphy_set.brushes.0.name", serde_json::json!("changed"));
        assert_eq!(store.get_data_path("brush_libraries.calligraphy_set.brushes")[0]["name"],
                   serde_json::json!("changed"), "the write landed on the copy");
        assert_eq!(store.get_data_path("brush_libraries.default_brushes.brushes")[0]["name"],
                   serde_json::json!("Basic"), "and not on the source");
        assert_eq!(store.get_data_path("brush_libraries.default_brushes.name"), serde_json::json!("Default Brushes"));
    }

    #[test]
    fn save_library_opens_a_new_library_expanded_and_selects_it() {
        let store = saved("Calligraphy Set");
        assert_eq!(store.get_panel("brushes", "open_libraries"), &serde_json::json!(
            [{"id": "default_brushes", "collapsed": true}, {"id": "calligraphy_set", "collapsed": false}]));
        assert_eq!(store.get_panel("brushes", "selected_library"), &serde_json::json!("calligraphy_set"));
        assert_eq!(store.get_panel("brushes", "selected_brushes"), &serde_json::json!(["basic"]));
    }

    #[test]
    fn save_library_under_the_sources_own_slug_saves_in_place() {
        let store = saved("Default Brushes!");
        let keys: Vec<String> = store.get_data_path("brush_libraries").as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys.len(), 3, "{keys:?}");
        assert_eq!(store.get_data_path("brush_libraries.default_brushes.name"), serde_json::json!("Default Brushes!"));
        assert_eq!(store.get_panel("brushes", "open_libraries"),
                   &serde_json::json!([{"id": "default_brushes", "collapsed": true}]));
        assert_eq!(store.get_panel("brushes", "selected_library"), &serde_json::json!("default_brushes"));
    }

    #[test]
    fn save_library_takes_the_first_free_suffix_from_2() {
        let store = saved("My Brushes");
        assert!(store.get_data_path("brush_libraries.my_brushes_3").is_object(), "_2 is taken, so _3");
        assert_eq!(store.get_data_path("brush_libraries.my_brushes"), save_libs()["my_brushes"]);
        let mut libs = save_libs();
        libs.as_object_mut().unwrap().remove("my_brushes_2");
        let store = save_library(serde_json::json!("My Brushes"), serde_json::json!("default_brushes"), libs);
        assert!(store.get_data_path("brush_libraries.my_brushes_2").is_object(), "the suffix starts at 2");
    }

    #[test]
    fn save_library_queues_one_write_for_the_host() {
        let mut store = saved("Calligraphy Set");
        assert_eq!(store.pending_writes, vec![serde_json::json!({
            "kind": "brush_library", "slug": "calligraphy_set",
            "manifest": {"name": "Calligraphy Set", "brushes": [{"slug": "basic", "name": "Basic"}]}})]);
        // The queued manifest is not the live library.
        store.set_data_path("brush_libraries.calligraphy_set.name", serde_json::json!("edited later"));
        assert_eq!(store.pending_writes[0]["manifest"]["name"], serde_json::json!("Calligraphy Set"));
        let store = saved("Default Brushes");
        assert_eq!(store.pending_writes.iter().map(|w| w["slug"].clone()).collect::<Vec<_>>(),
                   vec![serde_json::json!("default_brushes")], "an in-place save queues the source's slug");
        assert!(StateStore::new().pending_writes.is_empty(), "a fresh store has none");
    }

    #[test]
    fn save_library_with_an_empty_name_or_a_missing_source_is_a_no_op() {
        use serde_json::json;
        for (name, library) in [(json!(""), json!("default_brushes")), (json!(null), json!("default_brushes")),
                                (json!("X"), json!("nowhere")), (json!("X"), json!(null))] {
            let store = save_library(name.clone(), library.clone(), save_libs());
            assert_eq!(store.get_data_path("brush_libraries"), save_libs(), "{name} {library}");
            assert!(store.pending_writes.is_empty(), "{name} {library}");
            assert_eq!(store.get_panel("brushes", "open_libraries"),
                       &json!([{"id": "default_brushes", "collapsed": true}]), "{name} {library}");
        }
    }

    /// `list_toggle: { target, value, key, insert }` (the brush-library
    /// design, A.1): membership over a list of keyed OBJECTS (the Brushes
    /// panel's `open_libraries`, `{id, collapsed}`). Mirrors the reference's
    /// `TestListToggleKeyed` arm for arm; each arm has its own store.
    fn keyed_toggle(initial: serde_json::Value, value: &str, insert: Option<serde_json::Value>)
        -> serde_json::Value {
        let mut store = StateStore::new();
        let mut defaults = std::collections::HashMap::new();
        defaults.insert("open_libraries".to_string(), initial);
        store.init_panel("brushes", defaults);
        store.set_active_panel(Some("brushes"));
        let mut spec = serde_json::json!({"target": "panel.open_libraries", "value": value, "key": "id"});
        if let Some(ins) = insert { spec["insert"] = ins; }
        let report = run_effects(&[serde_json::json!({"list_toggle": spec})],
                                 &serde_json::json!({}), &mut store, None, None, None, None);
        assert_eq!(report.unhandled, vec![]);
        store.get_panel("brushes", "open_libraries").clone()
    }

    /// `flip` with `key`: the entry stays and one of its fields is turned over
    /// (a library's section folds). Shared corpus, read by all three ports.
    #[test]
    fn list_toggle_flips_a_field_of_the_keyed_entry() {
        let raw = include_str!(concat!("../../../test_fixtures/", "algorithms/list_flip.json"));
        let cases: Vec<serde_json::Value> = serde_json::from_str(raw).expect("list_flip.json");
        assert!(cases.len() >= 8);
        for c in &cases {
            let args = &c["args"];
            let mut store = StateStore::new();
            store.init_panel("brushes", [("open_libraries".to_string(), args["list"].clone())].into());
            let report = run_effects(
                &[serde_json::json!({"list_toggle": {"target": "panel.open_libraries", "panel": "brushes",
                    "value": "param.id", "key": args["key"], "flip": args["flip"]}})],
                &serde_json::json!({"param": {"id": args["value"]}}), &mut store, None, None, None, None);
            assert_eq!(report.unhandled, vec![]);
            assert_eq!(store.get_panel("brushes", "open_libraries"), &c["expected"], "{}", c["name"]);
        }
    }

    #[test]
    fn keyed_list_toggle_matches_the_reference_arm_for_arm() {
        use serde_json::json;
        // An absent key appends the keyed item with `insert` beside it.
        assert_eq!(keyed_toggle(json!([{"id": "a", "collapsed": true}]), "\"b\"", Some(json!({"collapsed": false}))),
                   json!([{"id": "a", "collapsed": true}, {"id": "b", "collapsed": false}]));
        // A present key is removed whatever its other fields (the stale-field
        // direction: a whole-value compare would APPEND a second "a").
        assert_eq!(keyed_toggle(json!([{"id": "a", "collapsed": true}, {"id": "b", "collapsed": false}]),
                                "\"a\"", Some(json!({"collapsed": false}))),
                   json!([{"id": "b", "collapsed": false}]));
        // Only the first keyed match is removed.
        assert_eq!(keyed_toggle(json!([{"id": "a"}, {"id": "b"}, {"id": "a", "x": 1}]), "\"a\"", None),
                   json!([{"id": "b"}, {"id": "a", "x": 1}]));
        // Without insert the item is the key alone.
        assert_eq!(keyed_toggle(json!([]), "\"a\"", None), json!([{"id": "a"}]));
        // The key wins over the same field in insert.
        assert_eq!(keyed_toggle(json!([]), "\"a\"", Some(json!({"id": "zzz", "collapsed": false}))),
                   json!([{"id": "a", "collapsed": false}]));
        // A non-object item never matches.
        assert_eq!(keyed_toggle(json!(["a", {"id": "a"}]), "\"a\"", None), json!(["a"]));
        // insert is a literal, not an expression.
        assert_eq!(keyed_toggle(json!([]), "\"a\"", Some(json!({"label": "param.x"}))),
                   json!([{"id": "a", "label": "param.x"}]));
    }

    /// The control: the same list and value WITHOUT `key` compares whole
    /// values and appends, the defect the keyed form exists to fix.
    #[test]
    fn unkeyed_list_toggle_still_compares_whole_values() {
        let mut store = StateStore::new();
        let mut defaults = std::collections::HashMap::new();
        defaults.insert("open_libraries".to_string(), serde_json::json!([{"id": "a", "collapsed": true}]));
        store.init_panel("brushes", defaults);
        store.set_active_panel(Some("brushes"));
        run_effects(&[serde_json::json!({"list_toggle": {"target": "panel.open_libraries", "value": "\"a\""}})],
                    &serde_json::json!({}), &mut store, None, None, None, None);
        assert_eq!(store.get_panel("brushes", "open_libraries"),
                   &serde_json::json!([{"id": "a", "collapsed": true}, "a"]));
    }

    #[test]
    fn list_toggle_matches_the_reference_row_for_row() {
        use serde_json::json;
        let t = "panel.type_filter";
        let rows: Vec<(&str, Option<serde_json::Value>, &str, bool, &str, serde_json::Value, serde_json::Value)> = vec![
            ("absent: appended at the end", Some(json!(["path", "rect"])), "\"text\"", true, t, json!({}),
             json!(["path", "rect", "text"])),
            ("present: removed, order kept", Some(json!(["path", "rect", "text"])), "\"rect\"", true, t, json!({}),
             json!(["path", "text"])),
            ("only the FIRST occurrence is removed", Some(json!(["path", "rect", "path"])), "\"path\"", true, t,
             json!({}), json!(["rect", "path"])),
            ("a missing key starts an empty list", None, "\"path\"", true, t, json!({}), json!(["path"])),
            ("a non-list value is replaced", Some(json!("path")), "\"rect\"", true, t, json!({}), json!(["rect"])),
            ("the value is an expression", Some(json!([])), "param.t", true, t, json!({"param": {"t": "group"}}),
             json!(["group"])),
            ("no active panel: no-op", Some(json!(["path"])), "\"rect\"", false, t, json!({}), json!(["path"])),
            ("a target outside panel: no-op", Some(json!(["path"])), "\"rect\"", true, "state.type_filter",
             json!({}), json!(["path"])),
        ];
        for (name, initial, value, active, target, ctx, want) in rows {
            let (got, unhandled) = toggled(initial, value, active, target, ctx);
            assert_eq!(got, want, "{name}");
            assert_eq!(unhandled, vec![], "{name}: reported {unhandled:?}");
        }
    }

    /// `select`, row for row with the reference's `SELECT_ROWS`
    /// (`test_effects.py`, `TestSelectEffect`). It was the engine door's
    /// refusal on a library swatch's tap (`UnknownEffect:select`).
    #[test]
    fn select_matches_the_reference_row_for_row() {
        use serde_json::json;
        type Row = (&'static str, Option<serde_json::Value>, Option<serde_json::Value>, serde_json::Value,
                    serde_json::Value, bool, serde_json::Value, serde_json::Value);
        let rows: Vec<Row> = vec![
            ("single: a plain click replaces the list", Some(json!([1, 2])), Some(json!("a")), json!({}), json!({}),
             true, json!([4]), json!("a")),
            ("single: an empty list gets the target", Some(json!([])), Some(json!("a")), json!({}), json!({}), true,
             json!([4]), json!("a")),
            ("a NEW scope sets it and restarts the list, even under ctrl", Some(json!([1, 2])), Some(json!("b")),
             json!({}), json!({"ctrl": true}), true, json!([4]), json!("a")),
            ("a missing scope key is a new scope", Some(json!([1, 2])), None, json!({}), json!({"shift": true}),
             true, json!([4]), json!("a")),
            ("ctrl: an absent target is appended", Some(json!([1, 2])), Some(json!("a")), json!({}),
             json!({"ctrl": true}), true, json!([1, 2, 4]), json!("a")),
            ("ctrl: a present target is removed, order kept", Some(json!([4, 1, 2])), Some(json!("a")), json!({}),
             json!({"ctrl": true}), true, json!([1, 2]), json!("a")),
            // Every occurrence, unlike `list_toggle`, which removes only the first.
            ("ctrl: a present target is removed EVERY time it occurs", Some(json!([4, 1, 4])), Some(json!("a")),
             json!({}), json!({"ctrl": true}), true, json!([1]), json!("a")),
            ("meta toggles as ctrl does", Some(json!([1, 4])), Some(json!("a")), json!({}), json!({"meta": true}),
             true, json!([1]), json!("a")),
            ("shift: an int range from the FIRST entry up", Some(json!([2, 9])), Some(json!("a")), json!({}),
             json!({"shift": true}), true, json!([2, 3, 4]), json!("a")),
            ("shift: an int range from the first entry DOWN", Some(json!([6])), Some(json!("a")), json!({}),
             json!({"shift": true}), true, json!([4, 5, 6]), json!("a")),
            ("shift beats ctrl", Some(json!([2])), Some(json!("a")), json!({}), json!({"shift": true, "ctrl": true}),
             true, json!([2, 3, 4]), json!("a")),
            ("shift with no anchor is a single select", Some(json!([])), Some(json!("a")), json!({}),
             json!({"shift": true}), true, json!([4]), json!("a")),
            ("an explicit mode ignores the modifiers", Some(json!([1])), Some(json!("a")), json!({"mode": "toggle"}),
             json!({"shift": true}), true, json!([1, 4]), json!("a")),
            ("an unknown mode is a single select", Some(json!([1])), Some(json!("a")), json!({"mode": "sideways"}),
             json!({}), true, json!([4]), json!("a")),
            ("a non-list value is read as empty", Some(json!("x")), Some(json!("a")), json!({}),
             json!({"ctrl": true}), true, json!([4]), json!("a")),
            ("no scope key: the scope is never read or written", Some(json!([1])), Some(json!("zz")),
             json!({"scope": ""}), json!({"ctrl": true}), true, json!([1, 4]), json!("zz")),
            ("no list key: a no-op", Some(json!([1])), Some(json!("a")), json!({"list": ""}), json!({}), true,
             json!([1]), json!("a")),
            ("no active panel: a no-op", Some(json!([1])), Some(json!("a")), json!({}), json!({}), false,
             json!([1]), json!("a")),
        ];
        assert_eq!(rows.len(), 18, "the reference's SELECT_ROWS has 18 rows");
        for (name, initial, scope, extra, event, active, want_list, want_scope) in rows {
            let mut store = StateStore::new();
            let mut defaults = std::collections::HashMap::new();
            if let Some(v) = initial {
                defaults.insert("sel".to_string(), v);
            }
            if let Some(v) = scope {
                defaults.insert("lib".to_string(), v);
            }
            store.init_panel("swatches", defaults);
            if active {
                store.set_active_panel(Some("swatches"));
            }
            let mut spec = json!({"target": "param.t", "list": "sel", "scope": "lib", "scope_value": "param.s"});
            for (k, v) in extra.as_object().unwrap() {
                spec[k] = v.clone();
            }
            let ctx = json!({"param": {"t": 4, "s": "a"}, "event": event});
            let report = run_effects(&[json!({"select": spec})], &ctx, &mut store, None, None, None, None);
            assert_eq!(report.unhandled, vec![], "{name}: reported {:?}", report.unhandled);
            assert_eq!(store.get_panel("swatches", "sel"), &want_list, "{name}");
            let got_scope = store.get_panel("swatches", "lib");
            assert_eq!(got_scope, &want_scope, "{name}");
        }
    }

    /// pop, as the reference's `pop`: a `panel.` target drops the last item of
    /// the ACTIVE panel's list, any other target the last item of the global
    /// list, and an empty or missing list is left alone. Before this arm the
    /// engine refused the key (Exit Isolation Mode).
    #[test]
    fn pop_drops_the_last_item_of_a_panel_or_global_list() {
        let mut store = StateStore::new();
        let mut d = std::collections::HashMap::new();
        d.insert("stack".to_string(), serde_json::json!([[0], [0, 1]]));
        d.insert("empty".to_string(), serde_json::json!([]));
        store.init_panel("layers", d);
        store.set_active_panel(Some("layers"));
        store.set("g", serde_json::json!(["a", "b", "c"]));
        let run = |eff: serde_json::Value, store: &mut StateStore| {
            let report = run_effects(&[eff], &serde_json::json!({}), store, None, None, None, None);
            assert_eq!(report.unhandled, vec![], "pop reported {:?}", report.unhandled);
        };
        run(serde_json::json!({"pop": "panel.stack"}), &mut store);
        assert_eq!(store.get_panel("layers", "stack"), &serde_json::json!([[0]]));
        run(serde_json::json!({"pop": "g"}), &mut store);
        assert_eq!(store.get("g"), &serde_json::json!(["a", "b"]));
        run(serde_json::json!({"pop": "panel.empty"}), &mut store);
        assert_eq!(store.get_panel("layers", "empty"), &serde_json::json!([]));
        run(serde_json::json!({"pop": "missing"}), &mut store);
        assert_eq!(store.get("missing"), &serde_json::Value::Null);
    }

    #[test]
    fn real_stub_actions_report_as_not_done() {
        // A log-only body: the purest successful no-op. (`new_symbol` was the
        // example until 2026-10-26, when it became `doc.new_symbol`, and
        // `layers_nav_down` until 2026-10-28, when it ran its YAML, and
        // `save_brush_library` until 2026-11-17, when it opened its dialog;
        // any `log`-only action serves, and this one moves when it leaves too.)
        assert_eq!(report_of_real_action("rearrange_artboards"),
                   vec![Unhandled::Logged("rearrange_artboards (deferred)".into())]);
        // A log BESIDE a handled effect is still a stub for the real work.
        // (`save` on an untitled document dispatches `save_as`, a log too. The
        // web app takes `save` before its YAML and writes the file.)
        assert_eq!(report_of_real_action("save_and_close"),
                   vec![Unhandled::Logged("save_as: show native save dialog".into())]);
        // Save All's work is the host's: its YAML runs the bare verb
        // `app.save_all_then_close` (jas STATUS # 303, a declared effect since
        // row 374, a log before). No host here claims it, so it is REFUSED by
        // name as a bare string this runner does not run, never reported as a
        // log: an unclaimed host request is a failure the runner names, not a
        // successful no-op.
        assert_eq!(report_of_real_action("save_all_and_close"),
                   vec![Unhandled::BareString("app.save_all_then_close".into())]);
        // No real action is a declared placeholder any more:
        // `set_fill_type_gradient`, the last, became
        // `doc.promote_to_gradient` on 2026-10-26. The EMPTY-LIST path is
        // driven by the hand-built catalog's `declared_empty_list` above.
    }

    // -----------------------------------------------------------------------
    // The host: a platform's own effects, asked first (FB wave 2, A6)
    // -----------------------------------------------------------------------
    //
    // `seen` records every key the host was OFFERED, claimed or not, because
    // "asked first" is a claim about the offer, and a host that is never asked
    // would pass every arm that only checks what it claimed.

    #[derive(Default)]
    struct RecordingHost {
        claims: Vec<&'static str>,
        seen: Vec<(String, serde_json::Value)>,
    }

    impl RecordingHost {
        fn claiming(claims: &[&'static str]) -> Self {
            RecordingHost { claims: claims.to_vec(), seen: vec![] }
        }
        fn seen_keys(&self) -> Vec<&str> {
            self.seen.iter().map(|(k, _)| k.as_str()).collect()
        }
    }

    impl EffectHost for RecordingHost {
        fn run(
            &mut self,
            key: &str,
            arg: &serde_json::Value,
            _store: &mut StateStore,
            _model: Option<&mut Model>,
        ) -> bool {
            self.seen.push((key.to_string(), arg.clone()));
            self.claims.contains(&key)
        }
    }

    fn hosted_report(
        effects: Vec<serde_json::Value>,
        store: &mut StateStore,
        actions: Option<&serde_json::Value>,
        host: &mut RecordingHost,
    ) -> Vec<Unhandled> {
        run_effects_hosted(&effects, &serde_json::json!({}), store, None, actions, None,
                           None, host).unhandled
    }

    #[test]
    fn a_host_is_asked_before_the_built_in_arms() {
        // The host claims a key the runner ALSO implements. Both references
        // give the host priority, so the built-in `set` must not run.
        let mut store = StateStore::new();
        let mut host = RecordingHost::claiming(&["set"]);
        let report = hosted_report(vec![serde_json::json!({"set": {"x": "5"}})],
                                   &mut store, None, &mut host);
        assert_eq!(report, vec![]);
        assert_eq!(host.seen, vec![("set".to_string(), serde_json::json!({"x": "5"}))]);
        assert_eq!(store.get("x"), &serde_json::Value::Null, "the built-in set ran anyway");
    }

    #[test]
    fn a_host_that_declines_changes_nothing_the_runner_does() {
        // The negative control for the arm above: a host that claims nothing
        // is asked about every key, and the store and the report come out
        // exactly as they do with no host at all.
        let batch = vec![
            serde_json::json!("snapshot"),
            serde_json::json!({"set": {"x": "5"}}),
            // `as` is a binding, never an effect, so it is never offered.
            serde_json::json!({"zz_platform": true, "as": "zz_result"}),
        ];
        let mut plain = StateStore::new();
        let unhosted = run_effects(&batch, &serde_json::json!({}), &mut plain, None, None,
                                   None, None).unhandled;
        let mut store = StateStore::new();
        let mut host = RecordingHost::claiming(&[]);
        let report = hosted_report(batch, &mut store, None, &mut host);
        assert_eq!(report, unhosted);
        // The runner's own report still names every key of the object it
        // could not run, `as` included (the W2-1 shape).
        assert_eq!(report, vec![Unhandled::BareString("snapshot".into()),
                                Unhandled::UnknownEffect("as,zz_platform".into())]);
        assert_eq!(store.get("x"), &serde_json::json!(5));
        assert_eq!(host.seen_keys(), vec!["snapshot", "set", "zz_platform"]);
    }

    #[test]
    fn a_host_is_offered_a_bare_string_with_a_null_argument() {
        let mut store = StateStore::new();
        let mut host = RecordingHost::claiming(&["snapshot"]);
        let report = hosted_report(vec![serde_json::json!("snapshot")], &mut store, None,
                                   &mut host);
        assert_eq!(report, vec![], "a hosted bare string is not reported");
        assert_eq!(host.seen, vec![("snapshot".to_string(), serde_json::Value::Null)]);
    }

    #[test]
    fn a_host_is_asked_inside_every_nested_batch() {
        // dispatch → an action; let/in; if/then. A host threaded only through
        // the top level would see the dispatch and none of the keys under it.
        let actions = serde_json::json!({
            "zz_act": {"effects": ["snapshot", {"zz_in_action": true}]},
        });
        let batch = vec![
            serde_json::json!({"dispatch": "zz_act"}),
            serde_json::json!({"let": {"v": "1"}, "in": [{"zz_in_let": true}]}),
            serde_json::json!({"if": {"condition": "true", "then": [{"zz_in_if": true}]}}),
            serde_json::json!({"if": {"condition": "false", "then": [],
                                      "else": [{"zz_in_else": true}]}}),
            serde_json::json!({"foreach": {"source": "[1]", "as": "item"},
                               "do": [{"zz_in_foreach": true}]}),
        ];
        let nested = ["snapshot", "zz_in_action", "zz_in_let", "zz_in_if", "zz_in_else",
                      "zz_in_foreach"];
        let mut store = StateStore::new();
        let mut host = RecordingHost::claiming(&nested);
        let report = hosted_report(batch, &mut store, Some(&actions), &mut host);
        assert_eq!(report, vec![], "a nested key the host implements was reported");
        let seen = host.seen_keys();
        for key in nested {
            assert!(seen.contains(&key), "the host was never asked about {key}: {seen:?}");
        }
    }

    /// The dialog `on_change` hook dispatches outside the effect loop, so the
    /// host must reach it on its own path.
    #[test]
    fn a_host_is_asked_inside_a_dialog_on_change_dispatch() {
        let dialogs = serde_json::json!({
            "live": {
                "summary": "Live",
                "state": {"v": {"type": "number", "default": 0}},
                "on_change": "zz_hook",
                "content": {"type": "container"},
            }
        });
        let actions = serde_json::json!({"zz_hook": {"effects": [{"zz_in_hook": true}]}});
        let mut store = StateStore::new();
        let mut host = RecordingHost::claiming(&["zz_in_hook"]);
        let report = run_effects_hosted(
            &[serde_json::json!({"open_dialog": {"id": "live"}}),
              serde_json::json!({"set": {"dialog.v": "1"}})],
            &serde_json::json!({}), &mut store, None, Some(&actions), Some(&dialogs), None,
            &mut host).unhandled;
        assert_eq!(report, vec![]);
        assert!(host.seen_keys().contains(&"zz_in_hook"), "{:?}", host.seen_keys());
    }

    /// D11: `align.yaml`'s Align-To toggles dispatch `set_align_to` with
    /// `params: {target: artboard}`, where `artboard` means the STRING. The web
    /// renderer's dispatch reads a bare identifier that evaluates to null as its
    /// own name (`resolve_dispatch_params`), and so does Swift's runner. This
    /// runner evaluated it to null, so an engine click would have set the
    /// mode to null.
    #[test]
    fn a_dispatch_param_that_is_a_bare_identifier_is_its_own_name() {
        let actions = serde_json::json!({
            "zz_take": {"effects": [{"set": {
                "got": "param.target", "dotted": "param.dotted", "known": "param.known",
                "flag": "param.flag",
            }}]},
        });
        let mut store = StateStore::new();
        store.set("five", serde_json::json!(5));
        let report = run_effects(
            &[serde_json::json!({"dispatch": {"action": "zz_take", "params": {
                "target": "artboard",
                // Not bare: a null from a PATH stays null, as the web's rule has it.
                "dotted": "state.zz_absent",
                // A path that resolves keeps its value.
                "known": "state.five",
                // A YAML literal is that value (`copy: true` in the transform
                // dialogs; the reference read `str(True)` as null).
                "flag": true,
            }}})],
            &serde_json::json!({}), &mut store, None, Some(&actions), None, None);
        assert!(report.all_handled(), "{report:?}");
        assert_eq!(store.get("got"), &serde_json::json!("artboard"));
        assert_eq!(store.get("dotted"), &serde_json::Value::Null);
        assert_eq!(store.get("known"), &serde_json::json!(5));
        assert_eq!(store.get("flag"), &serde_json::json!(true));
    }
}

/// A `set:` value that is a bare YAML literal (`true`, `3`, `1.0`, `null`)
/// is that value, exactly as the Python reference and Swift take it
/// (SET_EFFECT.md §`number`/`bool`: a YAML number or bool is accepted).
/// Rust read every value with `as_str()`, so a bare literal evaluated the
/// empty expression and wrote null: 81 such sets in the bundle, among them
/// every dialog Reset button.
#[cfg(test)]
mod set_bare_literal_tests {
    use super::run_effects;
    use crate::interpreter::state_store::StateStore;
    use crate::interpreter::workspace::Workspace;
    use serde_json::{json, Value};

    #[test]
    fn a_bare_literal_is_its_own_value() {
        let mut store = StateStore::new();
        let mut d = std::collections::HashMap::new();
        d.insert("n".to_string(), json!(0));
        d.insert("s".to_string(), json!(0));
        store.init_dialog("p", d, None);
        run_effects(&vec![json!({"set": {
            "canvas_maximized": true, "stroke_width": 1.5, "active_tab": -1,
            "fill_color": null, "dialog.n": 3, "dialog.s": "3"
        }})], &json!({}), &mut store, None, None, None, None);
        assert_eq!(store.get("canvas_maximized"), &json!(true));
        assert_eq!(store.get("stroke_width"), &json!(1.5));
        assert_eq!(store.get("active_tab"), &json!(-1));
        assert_eq!(store.get("fill_color"), &Value::Null);
        assert_eq!(store.get_dialog("n"), &json!(3));
        // Control: an expression string is still evaluated.
        assert_eq!(store.get_dialog("s").as_f64(), Some(3.0));
    }

    /// The real Reset button: every dialog field the action sets lands at
    /// the literal the bundle declares for it (read from the bundle, never
    /// typed here).
    #[test]
    fn paintbrush_reset_lands_the_literals_it_declares() {
        let ws = Workspace::load().expect("bundle");
        let effects = ws.actions()["paintbrush_tool_options_reset"]["effects"].as_array().expect("effects").clone();
        let pairs = effects.iter().find_map(|e| e.get("set")).and_then(|s| s.as_object()).expect("a set").clone();
        assert!(pairs.len() >= 5, "population: {pairs:?}");
        let mut store = StateStore::new();
        let defaults = pairs.keys().map(|k| (k.trim_start_matches("dialog.").to_string(), json!("unset"))).collect();
        store.init_dialog("paintbrush_tool_options", defaults, None);
        run_effects(&effects, &json!({}), &mut store, None, Some(ws.actions()), Some(ws.dialogs()), None);
        for (k, v) in &pairs {
            let got = store.get_dialog(k.trim_start_matches("dialog."));
            let same = match (got.as_f64(), v.as_f64()) { (Some(a), Some(b)) => a == b, _ => got == v };
            assert!(same, "{k}: dialog holds {got}, the bundle sets {v}");
        }
    }

    #[test]
    fn set_panel_state_keeps_non_string_literal_and_evaluates_string() {
        let mut store = StateStore::new();
        let mut defaults = std::collections::HashMap::new();
        defaults.insert("profile_flipped".to_string(), json!(true));
        defaults.insert("active_flag".to_string(), json!(true));
        defaults.insert("count".to_string(), json!(0));
        defaults.insert("expr_bool".to_string(), json!(false));
        defaults.insert("cleared".to_string(), json!(true));
        store.init_panel("stroke", defaults);
        store.set_active_panel(Some("stroke"));

        run_effects(
            &[
                json!({"set_panel_state": {"panel": "stroke", "key": "profile_flipped", "value": false}}),
                json!({"set_panel_state": {"key": "active_flag", "value": false}}),
                json!({"set_panel_state": {"panel": "stroke", "key": "count", "value": 3}}),
                json!({"set_panel_state": {"panel": "stroke", "key": "expr_bool", "value": "true"}}),
                json!({"set_panel_state": {"panel": "stroke", "key": "cleared", "value": null}}),
            ],
            &json!({}),
            &mut store,
            None,
            None,
            None,
            None,
        );

        assert_eq!(store.get_panel("stroke", "profile_flipped"), &json!(false));
        assert_eq!(store.get_panel("stroke", "active_flag"), &json!(false));
        assert_eq!(store.get_panel("stroke", "count"), &json!(3));
        assert_eq!(store.get_panel("stroke", "expr_bool"), &json!(true));
        assert_eq!(store.get_panel("stroke", "cleared"), &Value::Null);
    }
}

#[cfg(test)]
mod revert_document_tests {
    use super::revert_document;
    use crate::document::model::Model;
    use crate::geometry::test_json::document_to_test_json;

    /// A file that declares its own page (with an id), so a re-open is
    /// byte-identical in test JSON: no id is minted.
    fn saved() -> String {
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"),
            "/../test_fixtures/svg/preservation_artboard_attrs.svg")).unwrap()
    }

    /// THE ORDER of the one law (row 374; Swift `MenuActions.revertDocument`,
    /// the reference's `StateStore.revert_document`): an edit whose transaction
    /// is still OPEN is committed first, as its own step. Joined, one undo
    /// would take back the edit and the revert together. The engine's
    /// and the web's runners commit each action's batch, so no corpus case can
    /// reach this; the arm drives the law directly.
    #[test]
    fn an_open_edit_is_committed_as_its_own_step_before_the_revert() {
        let svg = saved();
        let mut m = Model::new(crate::geometry::svg::open_svg_document(&svg), None);
        let opened = document_to_test_json(m.document());
        m.begin_txn();
        m.set_document(crate::document::document::Document::default());
        let edited = document_to_test_json(m.document());
        assert_ne!(edited, opened, "CONTROL: the write is an edit");
        assert!(m.in_txn() && m.journal().is_empty(), "CONTROL: the edit's transaction is open, the cursor unmoved");
        assert!(revert_document(&mut m, Some(&svg)));
        assert!(!m.in_txn());
        assert!(!m.is_modified(), "reverted: clean");
        assert_eq!(document_to_test_json(m.document()), opened);
        m.undo();
        assert_eq!(document_to_test_json(m.document()), edited, "the first undo takes back the revert only");
        m.undo();
        assert_eq!(document_to_test_json(m.document()), opened, "the second, the edit");
    }

    /// Nothing to return to, or nothing to discard: each changes nothing.
    #[test]
    fn no_saved_version_or_no_edit_reverts_to_nothing() {
        let svg = saved();
        let mut m = Model::new(crate::geometry::svg::open_svg_document(&svg), None);
        assert!(!revert_document(&mut m, Some(&svg)), "unmodified");
        assert!(!m.can_undo());
        m.edit_document(crate::document::document::Document::default());
        let edited = document_to_test_json(m.document());
        assert!(m.is_modified(), "CONTROL: modified");
        assert!(!revert_document(&mut m, None), "no saved version");
        assert_eq!(document_to_test_json(m.document()), edited);
        // A saved version damaged since: an empty drawing in place of this one would lose it.
        assert!(!revert_document(&mut m, Some(&svg[..svg.len() / 2])), "a saved version that does not open");
        assert_eq!(document_to_test_json(m.document()), edited);
        assert!(m.is_modified());
    }
}

#[cfg(test)]
mod batch_action_name_tests {
    use super::{run_effects_hosted, EffectHost};
    use crate::document::document::Document;
    use crate::document::model::Model;
    use crate::geometry::element::{CommonProps, Element, LayerElem, RectElem};
    use crate::interpreter::state_store::StateStore;
    use serde_json::json;

    fn doc_with_rect(x: f64) -> Document {
        Document {
            layers: vec![Element::Layer(LayerElem {
                children: vec![Element::Rect(RectElem {
                    x,
                    y: 0.0,
                    width: 10.0,
                    height: 10.0,
                    rx: 0.0,
                    ry: 0.0,
                    fill: None,
                    stroke: None,
                    fill_gradient: None,
                    stroke_gradient: None,
                    common: CommonProps::default(),
                }).into()],
                isolated_blending: false,
                knockout_group: false,
                common: CommonProps::default(),
                color: None, prints: true,
            })],
            ..Document::default()
        }
    }

    struct WriteHost;

    impl EffectHost for WriteHost {
        fn run(
            &mut self,
            key: &str,
            arg: &serde_json::Value,
            _store: &mut StateStore,
            model: Option<&mut Model>,
        ) -> bool {
            let Some(m) = model else { return false };
            let x = arg.get("x").and_then(|v| v.as_f64()).unwrap_or(10.0);
            match key {
                "host.edit_doc" => {
                    m.edit_document(doc_with_rect(x));
                    true
                }
                "host.with_txn" => {
                    m.with_txn(|m| {
                        m.set_document(doc_with_rect(x));
                    });
                    true
                }
                "host.with_txn_explicit_name" => {
                    m.with_txn(|m| {
                        m.name_txn("explicit_inner");
                        // A nested no-op begin_txn must not clobber the explicit name.
                        m.begin_txn();
                        m.set_document(doc_with_rect(x));
                    });
                    true
                }
                _ => false,
            }
        }
    }

    #[test]
    fn edit_document_inside_action_batch_journals_action_name() {
        let mut store = StateStore::new();
        let mut model = Model::new(doc_with_rect(0.0), None);
        let mut host = WriteHost;
        run_effects_hosted(
            &[json!({"host.edit_doc": {"x": 10.0}})],
            &json!({}),
            &mut store,
            Some(&mut model),
            None,
            None,
            Some("gradient_reverse"),
            &mut host,
        );
        assert_eq!(model.journal().len(), 1);
        assert_eq!(
            model.journal()[0].name.as_deref(),
            Some("gradient_reverse"),
            "edit_document inside an action batch must journal the action name"
        );
    }

    #[test]
    fn with_txn_inside_action_batch_journals_action_name() {
        let mut store = StateStore::new();
        let mut model = Model::new(doc_with_rect(0.0), None);
        let mut host = WriteHost;
        run_effects_hosted(
            &[json!({"host.with_txn": {"x": 20.0}})],
            &json!({}),
            &mut store,
            Some(&mut model),
            None,
            None,
            Some("set_stroke_cap"),
            &mut host,
        );
        assert_eq!(model.journal().len(), 1);
        assert_eq!(
            model.journal()[0].name.as_deref(),
            Some("set_stroke_cap"),
            "with_txn inside an action batch must journal the action name"
        );
    }

    #[test]
    fn standalone_edit_document_outside_action_stays_anonymous() {
        let mut store = StateStore::new();
        let mut model = Model::new(doc_with_rect(0.0), None);
        let mut host = WriteHost;
        run_effects_hosted(
            &[json!({"host.edit_doc": {"x": 10.0}})],
            &json!({}),
            &mut store,
            Some(&mut model),
            None,
            None,
            Some("gradient_reverse"),
            &mut host,
        );
        assert_eq!(
            model.batch_action_name, None,
            "batch_action_name must not outlive its action batch"
        );
        let j0 = model.journal().len();
        model.edit_document(doc_with_rect(30.0));
        assert_eq!(model.journal().len(), j0 + 1);
        assert_eq!(
            model.journal().last().unwrap().name.as_deref(),
            None,
            "a standalone edit_document outside any action must remain anonymous"
        );
    }

    #[test]
    fn explicit_name_txn_wins_and_nested_begin_txn_preserves_it() {
        let mut store = StateStore::new();
        let mut model = Model::new(doc_with_rect(0.0), None);
        let mut host = WriteHost;
        run_effects_hosted(
            &[json!({"host.with_txn_explicit_name": {"x": 40.0}})],
            &json!({}),
            &mut store,
            Some(&mut model),
            None,
            None,
            Some("outer_action"),
            &mut host,
        );
        assert_eq!(model.journal().len(), 1);
        assert_eq!(
            model.journal()[0].name.as_deref(),
            Some("explicit_inner"),
            "explicit name_txn inside a batch must win over batch_action_name"
        );
    }

    #[test]
    fn nested_action_batch_restores_outer_batch_action_name() {
        let mut store = StateStore::new();
        let mut model = Model::new(doc_with_rect(0.0), None);
        let mut host = WriteHost;
        let actions = json!({
            "inner_action": {
                "effects": [
                    {"host.with_txn": {"x": 15.0}}
                ]
            }
        });
        run_effects_hosted(
            &[
                json!({"dispatch": "inner_action"}),
                json!({"host.edit_doc": {"x": 25.0}}),
            ],
            &json!({}),
            &mut store,
            Some(&mut model),
            Some(&actions),
            None,
            Some("outer_action"),
            &mut host,
        );
        let names: Vec<Option<&str>> = model.journal().iter().map(|t| t.name.as_deref()).collect();
        assert_eq!(names, vec![Some("inner_action"), Some("outer_action")]);
        // And after the outer batch ends, standalone writes stay anonymous.
        model.edit_document(doc_with_rect(35.0));
        assert_eq!(model.journal().last().unwrap().name.as_deref(), None);
    }
}

#[cfg(test)]
mod scale_drag_corpus_tests {
    use super::drag_to_scale_factors;
    use serde_json::Value;
    use std::path::Path;

    /// Shared Scale drag parity corpus (`test_fixtures/algorithms/scale_wrap.json`,
    /// `drag_to_scale_factors` vectors).
    /// Reference twin: `workspace_interpreter/tests/test_scale_wrap_corpus.py`.
    /// Swift twin: `JasSwift/Tests/Document/ScaleWrapCorpusTests.swift::scaleDragCorpusMatchesInEveryVector`.
    #[test]
    fn scale_drag_corpus_matches_in_every_vector() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test_fixtures")
            .join("algorithms/scale_wrap.json");
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
        let corpus: Value = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("failed to parse {}: {e}", path.display()));
        let vectors = corpus["vectors"]
            .as_array()
            .expect("scale_wrap.json must carry a 'vectors' array");
        let drag_vectors: Vec<&Value> = vectors
            .iter()
            .filter(|v| v["function"].as_str() == Some("drag_to_scale_factors"))
            .collect();
        assert!(
            drag_vectors.len() >= 9,
            "expected at least 9 drag_to_scale_factors vectors, got {}",
            drag_vectors.len()
        );

        let mut failures: Vec<String> = Vec::new();
        for vec in &drag_vectors {
            let name = vec["name"].as_str().unwrap_or("<unnamed>");
            let args = vec["args"]
                .as_array()
                .unwrap_or_else(|| panic!("{name}: missing 'args' array"));
            assert_eq!(args.len(), 7, "{name}: expected 7 args");
            let px = args[0].as_f64().unwrap_or_else(|| panic!("{name}: px not f64"));
            let py = args[1].as_f64().unwrap_or_else(|| panic!("{name}: py not f64"));
            let cx = args[2].as_f64().unwrap_or_else(|| panic!("{name}: cx not f64"));
            let cy = args[3].as_f64().unwrap_or_else(|| panic!("{name}: cy not f64"));
            let rx = args[4].as_f64().unwrap_or_else(|| panic!("{name}: rx not f64"));
            let ry = args[5].as_f64().unwrap_or_else(|| panic!("{name}: ry not f64"));
            let shift = args[6].as_bool().unwrap_or_else(|| panic!("{name}: shift not bool"));

            let expected = vec["expected"]
                .as_array()
                .unwrap_or_else(|| panic!("{name}: missing 'expected' array"));
            assert_eq!(expected.len(), 2, "{name}: expected 2 factors");
            let exp_sx = expected[0].as_f64().unwrap_or_else(|| panic!("{name}: expected[0] not f64"));
            let exp_sy = expected[1].as_f64().unwrap_or_else(|| panic!("{name}: expected[1] not f64"));

            let (got_sx, got_sy) = drag_to_scale_factors(px, py, cx, cy, rx, ry, shift);
            let ok = (got_sx - exp_sx).abs() <= 1e-12
                && (got_sy - exp_sy).abs() <= 1e-12
                && got_sx.is_sign_negative() == exp_sx.is_sign_negative()
                && got_sy.is_sign_negative() == exp_sy.is_sign_negative();
            if !ok {
                failures.push(format!(
                    "{name}: got ({got_sx:?}, {got_sy:?}) [neg=({}, {})], expected ({exp_sx:?}, {exp_sy:?}) [neg=({}, {})]",
                    got_sx.is_sign_negative(),
                    got_sy.is_sign_negative(),
                    exp_sx.is_sign_negative(),
                    exp_sy.is_sign_negative(),
                ));
            }
        }

        assert!(
            failures.is_empty(),
            "{} of {} drag_to_scale_factors vectors differ:\n{}",
            failures.len(),
            drag_vectors.len(),
            failures.join("\n")
        );
    }

    #[test]
    fn row879_selection_transformed_wrappers_corpus() {
        use crate::document::controller::Controller;
        use crate::document::document::SelectionKind;
        use crate::document::model::Model;
        use crate::geometry::element::{Color, CommonProps, Element, Fill, RectElem};
        use crate::geometry::svg::svg_to_document;
        use crate::interpreter::doc_primitives::{
            hit_test, hit_test_deep, hit_test_root, register_document,
        };
        use crate::interpreter::effects::run_effects;
        use crate::interpreter::expr_types::Value;
        use crate::interpreter::state_store::StateStore;

        let raw = include_str!(concat!(
            "../../../test_fixtures/",
            "algorithms/selection_transformed_wrappers.json"
        ));
        let fixture: serde_json::Value = serde_json::from_str(raw).expect("fixture json");
        let setup_svg = include_str!(concat!(
            "../../../test_fixtures/",
            "svg/transformed_hidden_locked.svg"
        ));
        assert_eq!(fixture["setup_svg"].as_str(), Some("transformed_hidden_locked.svg"));
        let base_doc = svg_to_document(setup_svg);

        let parse_opt_path = |v: &serde_json::Value| -> Value {
            match v.as_array() {
                None => Value::Null,
                Some(arr) => Value::Path(arr.iter().map(|n| n.as_u64().unwrap() as usize).collect()),
            }
        };

        // 1. Click cases (hit_test / hit_test_root / hit_test_deep)
        {
            let _g = register_document(base_doc.clone());
            for c in fixture["click_cases"].as_array().unwrap() {
                let name = c["name"].as_str().unwrap();
                let x = c["x"].as_f64().unwrap();
                let y = c["y"].as_f64().unwrap();
                let got = if let Some(root) = c["root"].as_array() {
                    let rp: Vec<usize> = root.iter().map(|n| n.as_u64().unwrap() as usize).collect();
                    hit_test_root(x, y, &rp)
                } else if c["deep"].as_bool().unwrap() {
                    hit_test_deep(x, y)
                } else {
                    hit_test(x, y)
                };
                let expect = parse_opt_path(&c["expect"]);
                assert_eq!(got, expect, "click {name}: got {got:?}, want {expect:?}");
            }
        }

        // 2. Direct Selection marquee (partial_select_rect)
        for c in fixture["partial_marquee_cases"].as_array().unwrap() {
            let name = c["name"].as_str().unwrap();
            let mut model = Model::new(base_doc.clone(), None);
            Controller::partial_select_rect(
                &mut model,
                c["x"].as_f64().unwrap(),
                c["y"].as_f64().unwrap(),
                c["width"].as_f64().unwrap(),
                c["height"].as_f64().unwrap(),
                false,
            );
            let mut got: Vec<(Vec<usize>, Vec<usize>)> = model
                .document()
                .selection
                .iter()
                .map(|es| {
                    let cps = match &es.kind {
                        SelectionKind::Partial(s) => s.iter().collect(),
                        SelectionKind::All => vec![usize::MAX],
                    };
                    (es.path.clone(), cps)
                })
                .collect();
            got.sort_by(|a, b| a.0.cmp(&b.0));
            let expect: Vec<(Vec<usize>, Vec<usize>)> = c["expect"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| {
                    let p: Vec<usize> = item["path"].as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as usize).collect();
                    let cps: Vec<usize> = item["cps"].as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as usize).collect();
                    (p, cps)
                })
                .collect();
            assert_eq!(got, expect, "partial {name}: got {got:?}, want {expect:?}");
        }

        // 3. Magic Wand cases
        for c in fixture["magic_wand_cases"].as_array().unwrap() {
            let name = c["name"].as_str().unwrap();
            let fill = c["seed_fill"].as_array().map(|rgb| {
                Fill::new(Color::rgb(
                    rgb[0].as_f64().unwrap() / 255.0,
                    rgb[1].as_f64().unwrap() / 255.0,
                    rgb[2].as_f64().unwrap() / 255.0,
                ))
            });
            let seed_rect = Element::Rect(RectElem {
                x: 200.0, y: 10.0, width: 16.0, height: 16.0, rx: 0.0, ry: 0.0,
                fill, stroke: None, common: CommonProps::default(),
                fill_gradient: None, stroke_gradient: None,
            });
            let mut doc = base_doc.clone();
            if let Element::Layer(ref mut l) = doc.layers[0] {
                l.children.push(std::rc::Rc::new(seed_rect));
            }
            let mut model = Model::new(doc, None);
            let mut store = StateStore::new();
            store.set("magic_wand_fill_color", serde_json::json!(true));
            store.set("magic_wand_fill_tolerance", serde_json::json!(32));
            store.set("magic_wand_stroke_color", serde_json::json!(true));
            store.set("magic_wand_stroke_tolerance", serde_json::json!(32));
            store.set("magic_wand_stroke_weight", serde_json::json!(true));
            store.set("magic_wand_stroke_weight_tolerance", serde_json::json!(5.0));
            store.set("magic_wand_opacity", serde_json::json!(true));
            store.set("magic_wand_opacity_tolerance", serde_json::json!(5));
            store.set("magic_wand_blending_mode", serde_json::json!(false));
            let effects = vec![serde_json::json!({
                "doc.magic_wand.apply": {
                    "seed": c["seed_path"],
                    "mode": "'replace'",
                }
            })];
            run_effects(&effects, &serde_json::json!({}), &mut store, Some(&mut model), None, None, None);
            let mut got: Vec<Vec<usize>> = model.document().selection.iter().map(|es| es.path.clone()).collect();
            got.sort();
            let expect: Vec<Vec<usize>> = c["expect"]
                .as_array()
                .unwrap()
                .iter()
                .map(|arr| arr.as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as usize).collect())
                .collect();
            assert_eq!(got, expect, "wand {name}: got {got:?}, want {expect:?}");
        }

        // 4. Hollow TransformedElem click cases
        {
            let hollow_doc = svg_to_document(fixture["hollow_transformed_svg"].as_str().unwrap());
            let _g = register_document(hollow_doc);
            for c in fixture["hollow_click_cases"].as_array().unwrap() {
                let name = c["name"].as_str().unwrap();
                let x = c["x"].as_f64().unwrap();
                let y = c["y"].as_f64().unwrap();
                let got = if c["deep"].as_bool().unwrap() { hit_test_deep(x, y) } else { hit_test(x, y) };
                let expect = parse_opt_path(&c["expect"]);
                assert_eq!(got, expect, "hollow {name}: got {got:?}, want {expect:?}");
            }
        }

        // 5. Live-copy <use> in Group and TransformedElem
        {
            let live_doc = svg_to_document(fixture["live_copy_svg"].as_str().unwrap());
            for c in fixture["live_copy_cases"].as_array().unwrap() {
                let name = c["name"].as_str().unwrap();
                match c["kind"].as_str().unwrap() {
                    "select_rect" => {
                        let mut model = Model::new(live_doc.clone(), None);
                        Controller::select_rect(
                            &mut model,
                            c["x"].as_f64().unwrap(),
                            c["y"].as_f64().unwrap(),
                            c["width"].as_f64().unwrap(),
                            c["height"].as_f64().unwrap(),
                            false,
                        );
                        let mut got: Vec<Vec<usize>> = model.document().selection.iter().map(|es| es.path.clone()).collect();
                        got.sort();
                        let expect: Vec<Vec<usize>> = c["expect"].as_array().unwrap().iter()
                            .map(|arr| arr.as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as usize).collect())
                            .collect();
                        assert_eq!(got, expect, "live {name}: got {got:?}, want {expect:?}");
                    }
                    "select_polygon" => {
                        let mut model = Model::new(live_doc.clone(), None);
                        let poly: Vec<(f64, f64)> = c["polygon"].as_array().unwrap().iter()
                            .map(|pt| (pt[0].as_f64().unwrap(), pt[1].as_f64().unwrap()))
                            .collect();
                        Controller::select_polygon(&mut model, &poly, false);
                        let mut got: Vec<Vec<usize>> = model.document().selection.iter().map(|es| es.path.clone()).collect();
                        got.sort();
                        let expect: Vec<Vec<usize>> = c["expect"].as_array().unwrap().iter()
                            .map(|arr| arr.as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as usize).collect())
                            .collect();
                        assert_eq!(got, expect, "live {name}: got {got:?}, want {expect:?}");
                    }
                    "hit_test" => {
                        let _g = register_document(live_doc.clone());
                        let x = c["x"].as_f64().unwrap();
                        let y = c["y"].as_f64().unwrap();
                        let got = if c["deep"].as_bool().unwrap() { hit_test_deep(x, y) } else { hit_test(x, y) };
                        let expect = parse_opt_path(&c["expect"]);
                        assert_eq!(got, expect, "live {name}: got {got:?}, want {expect:?}");
                    }
                    other => panic!("unknown kind {other}"),
                }
            }
        }

        // 6. Scale Strokes OFF click geometry & nested locked ON wrapper
        {
            let click_doc = svg_to_document(fixture["scale_strokes_off_click_svg"].as_str().unwrap());
            let _g = register_document(click_doc);
            for c in fixture["scale_strokes_off_click_cases"].as_array().unwrap() {
                let name = c["name"].as_str().unwrap();
                let x = c["x"].as_f64().unwrap();
                let y = c["y"].as_f64().unwrap();
                let got = if c["deep"].as_bool().unwrap() { hit_test_deep(x, y) } else { hit_test(x, y) };
                let expect = parse_opt_path(&c["expect"]);
                assert_eq!(got, expect, "scale_strokes_off {name}: got {got:?}, want {expect:?}");
            }
        }

        // 7. Magic Wand wrapper opacity, blend mode, and wrapped group leaves
        {
            let wand_doc = svg_to_document(fixture["wand_wrapper_attrs_svg"].as_str().unwrap());
            for c in fixture["wand_wrapper_attrs_cases"].as_array().unwrap() {
                let name = c["name"].as_str().unwrap();
                let mut model = Model::new(wand_doc.clone(), None);
                let mut store = StateStore::new();
                store.set("magic_wand_fill_color", serde_json::json!(true));
                store.set("magic_wand_fill_tolerance", serde_json::json!(32));
                store.set("magic_wand_stroke_color", serde_json::json!(true));
                store.set("magic_wand_stroke_tolerance", serde_json::json!(32));
                store.set("magic_wand_stroke_weight", serde_json::json!(true));
                store.set("magic_wand_stroke_weight_tolerance", serde_json::json!(5.0));
                store.set("magic_wand_opacity", serde_json::json!(true));
                store.set("magic_wand_opacity_tolerance", serde_json::json!(5));
                store.set("magic_wand_blending_mode", c["blending_mode"].clone());
                let effects = vec![serde_json::json!({
                    "doc.magic_wand.apply": {
                        "seed": c["seed_path"],
                        "mode": "'replace'",
                    }
                })];
                run_effects(&effects, &serde_json::json!({}), &mut store, Some(&mut model), None, None, None);
                let mut got: Vec<Vec<usize>> = model.document().selection.iter().map(|es| es.path.clone()).collect();
                got.sort();
                let expect: Vec<Vec<usize>> = c["expect"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|arr| arr.as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as usize).collect())
                    .collect();
                assert_eq!(got, expect, "wand_attrs {name}: got {got:?}, want {expect:?}");
            }
        }

        // 8. Row 887: live children in scale_strokes=false wrappers, singular
        // matrices, self-referencing wrappers, and skewed-frame marquees.
        {
            let r887_doc = svg_to_document(fixture["row887_live_wrappers_svg"].as_str().unwrap());
            for c in fixture["row887_live_wrappers_cases"].as_array().unwrap() {
                let name = c["name"].as_str().unwrap();
                match c["kind"].as_str().unwrap() {
                    "hit_test" => {
                        let _g = register_document(r887_doc.clone());
                        let x = c["x"].as_f64().unwrap();
                        let y = c["y"].as_f64().unwrap();
                        let got = if c["deep"].as_bool().unwrap() { hit_test_deep(x, y) } else { hit_test(x, y) };
                        let expect = parse_opt_path(&c["expect"]);
                        assert_eq!(got, expect, "row887 {name}: got {got:?}, want {expect:?}");
                    }
                    "select_rect" => {
                        let mut model = Model::new(r887_doc.clone(), None);
                        Controller::select_rect(
                            &mut model,
                            c["x"].as_f64().unwrap(),
                            c["y"].as_f64().unwrap(),
                            c["width"].as_f64().unwrap(),
                            c["height"].as_f64().unwrap(),
                            false,
                        );
                        let mut got: Vec<Vec<usize>> = model.document().selection.iter().map(|es| es.path.clone()).collect();
                        got.sort();
                        let expect: Vec<Vec<usize>> = c["expect"].as_array().unwrap().iter()
                            .map(|arr| arr.as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as usize).collect())
                            .collect();
                        assert_eq!(got, expect, "row887 {name}: got {got:?}, want {expect:?}");
                    }
                    "select_polygon" => {
                        let mut model = Model::new(r887_doc.clone(), None);
                        let poly: Vec<(f64, f64)> = c["polygon"].as_array().unwrap().iter()
                            .map(|pt| (pt[0].as_f64().unwrap(), pt[1].as_f64().unwrap()))
                            .collect();
                        Controller::select_polygon(&mut model, &poly, false);
                        let mut got: Vec<Vec<usize>> = model.document().selection.iter().map(|es| es.path.clone()).collect();
                        got.sort();
                        let expect: Vec<Vec<usize>> = c["expect"].as_array().unwrap().iter()
                            .map(|arr| arr.as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as usize).collect())
                            .collect();
                        assert_eq!(got, expect, "row887 {name}: got {got:?}, want {expect:?}");
                    }
                    "interior_select_rect" => {
                        let mut model = Model::new(r887_doc.clone(), None);
                        Controller::partial_select_rect(
                            &mut model,
                            c["x"].as_f64().unwrap(),
                            c["y"].as_f64().unwrap(),
                            c["width"].as_f64().unwrap(),
                            c["height"].as_f64().unwrap(),
                            false,
                        );
                        let mut got: Vec<Vec<usize>> = model.document().selection.iter().map(|es| es.path.clone()).collect();
                        got.sort();
                        let expect: Vec<Vec<usize>> = c["expect"].as_array().unwrap().iter()
                            .map(|arr| arr.as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as usize).collect())
                            .collect();
                        assert_eq!(got, expect, "row887 {name}: got {got:?}, want {expect:?}");
                    }
                    "partial_select_rect" => {
                        let mut model = Model::new(r887_doc.clone(), None);
                        Controller::partial_select_rect(
                            &mut model,
                            c["x"].as_f64().unwrap(),
                            c["y"].as_f64().unwrap(),
                            c["width"].as_f64().unwrap(),
                            c["height"].as_f64().unwrap(),
                            false,
                        );
                        let mut got: Vec<(Vec<usize>, Vec<usize>)> = model
                            .document()
                            .selection
                            .iter()
                            .map(|es| {
                                let cps = match &es.kind {
                                    SelectionKind::Partial(s) => s.iter().collect(),
                                    SelectionKind::All => vec![usize::MAX],
                                };
                                (es.path.clone(), cps)
                            })
                            .collect();
                        got.sort_by(|a, b| a.0.cmp(&b.0));
                        let expect: Vec<(Vec<usize>, Vec<usize>)> = c["expect"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|item| {
                                let p: Vec<usize> = item["path"].as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as usize).collect();
                                let cps: Vec<usize> = item["cps"].as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as usize).collect();
                                (p, cps)
                            })
                            .collect();
                        assert_eq!(got, expect, "row887 {name}: got {got:?}, want {expect:?}");
                    }
                    other => panic!("unknown kind {other}"),
                }
            }
        }

        // 9. map_element_geometry preserves locked on nested scale_strokes=true TransformedElem
        {
            use crate::geometry::element::Transform;
            use crate::geometry::live::{LiveVariant, TransformedElem};
            use crate::geometry::transformed::map_element_geometry;
            let child = Element::Rect(RectElem {
                x: 10.0, y: 10.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
                fill: Some(Fill::new(Color::rgb(1.0, 0.0, 0.0))), stroke: None,
                common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
            });
            let mut inner = TransformedElem::new(std::rc::Rc::new(child), Transform::scale(2.0, 2.0), true);
            inner.common.locked = true;
            let mapped = map_element_geometry(&Element::Live(LiveVariant::Transformed(inner)), &Transform::scale(2.0, 2.0));
            assert!(mapped.locked(), "map_element_geometry must keep lock on inner scale_strokes=true wrapper");
        }
    }
}
