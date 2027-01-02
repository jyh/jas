//! A widget's BEHAVIOR, run in the engine (FB wave 2, A6).
//!
//! The shell reports what the user did to a control, as
//! `{"widget": "align_left_button", "event": "click", "alt": false}`. The engine
//! runs what the panel spec declares for that event, against its own store and
//! document. The shell never sees a behavior, an action, an expression or an
//! effect.
//!
//! # The order, and why each step is where it is
//!
//! 1. **The widget is found, or refused by name.** Refusals: `PanelNotHosted`
//!    (the colour panel's state is not in the store), `MissingTarget`, and
//!    `NotAddressable` (a widget under a `foreach`: its id names a template,
//!    not one row).
//! 2. **`disabled` is evaluated in the engine's scope**, and a disabled widget
//!    is refused as `Disabled`. The web app never gets this far, because the
//!    browser does not deliver a click to a disabled button. The engine has no
//!    DOM to do that for it.
//! 3. **The behaviors for the event are chosen**, each by its `condition`,
//!    against the scope plus `event.{alt,shift,meta,ctrl}`, as the web click
//!    handler does (`renderer.rs`, `build_mouse_event_handler`). Their effects,
//!    and then their action as a `dispatch`, form ONE batch. No behavior, or one
//!    with no body, is refused as `EmptyBehavior`.
//! 4. **PRE-FLIGHT.** The batch runs on CLONES of the store and the model. If
//!    the report names anything, NOTHING runs, and the refusal is
//!    `PlatformEffect` with `<Kind>:<payload>` of the first item. A
//!    half-applied behavior is worse than a refused one. The dry run is exact
//!    for THIS click: the report is dynamic, and a clone is the real state.
//!    ⛔ It is sound only because no panel behavior reaches an effect whose
//!    state lives outside the model and the store, and a host that holds such
//!    state (the engine's lent layout, a menu action's `layout:` effect)
//!    restores it in [`EffectHost::rewind`] before the real run. An arm below walks every
//!    panel and fails if one ever does.
//! 5. **The batch runs for real**, and the runner's owner rule makes it one
//!    undo step. The host runs `snapshot` as `begin_txn`, as the web renderer
//!    does, so the step is named by the action that opened it.
//!
//! # The value events (WIDGET_EVENTS.md, W2b-1b)
//!
//! A `commit`/`change` on an input kind and a `click`/`change` on a boolean
//! kind take the contract's procedures (`commit_value`, `press`) after step
//! 2. They share steps 4 and 5 (`run_batch`).
//! * **A commit** refuses `MissingValue` (no `value`) and `BadValue` (text the
//!   kind refuses, via `widget_commit::parse_commit`). Its batch is the bind
//!   write (`set_panel_state` of `event.value` into the widget's own panel,
//!   plus a `set` of the global the panel's `init:` two-way binds it to),
//!   then every `commit`/`change` behavior, in declaration order.
//! * **A press** negates the bound expression. A declared `click`/`change`
//!   behavior replaces the bind write.
//! * **Conditions:** a behavior's `condition` becomes an `if` inside the
//!   batch, so it reads the store after the bind write, as the reference does.
//! * **Inert:** a value widget with nothing to write and nothing declared is
//!   `EmptyBehavior`.
//! * **Oracle:** `test_fixtures/widget_events/corpus.json`, driven through the
//!   export in `ffi.rs`.
//!
//! # What this does NOT do, stated as negatives
//!
//! * `init:` is not evaluated when a panel's store scope is seeded (the web
//!   app does not evaluate it either). Align's `init:` only mirrors
//!   `state.yaml` defaults that agree with its own.
//! * A behavior's `params` go to the runner, which evaluates them. The web
//!   click handler resolves them first, against the render scope. The two agree
//!   on a bare identifier (`dispatch_param_value`), and they are not otherwise
//!   compared.
//! * There is no Artboards panel selection in the engine, so Artboard mode
//!   aligns to the FIRST artboard (`EngineHost::artboard_selection` is `[]`).
//! * A behavior that WRITES one of the colour slice's three `state.*` keys
//!   writes the store's copy only. No align behavior does.
//! * A PANEL widget bound to `dialog.<ident>` is not written (no panel carries
//!   such a bind). A widget of the open dialog writes it, through
//!   [`run_dialog_widget_behavior`] (`ffi::jas_dialog_event`).
//! * The door does not report how many behaviors ran, or whether the bind was
//!   written. The corpus's `behaviors_run` and `bind_written` are the
//!   reference's.

use serde_json::{json, Map, Value};

use crate::document::model::Model;
use crate::interpreter::align_host::{self, AlignInput};
use crate::interpreter::colour_host;
use crate::interpreter::gradient_host::{self, GRADIENT_PANEL};
use crate::interpreter::effects::{run_effects_hosted, EffectHost, Unhandled};
use crate::interpreter::expr::eval;
use crate::interpreter::state_store::StateStore;
use crate::interpreter::character_host::{self, CHARACTER_PANEL};
use crate::interpreter::paragraph_host::{self, PARAGRAPH_PANEL};

/// The Opacity panel's id: `workspace/panels/opacity.yaml`'s own top-level id.
const OPACITY_PANEL: &str = "opacity_panel_content";

use crate::interpreter::properties_host::{self, PROPERTIES_PANEL};
use crate::interpreter::stroke_host::{self, StrokePanelState, STROKE_PANEL};
use crate::interpreter::widget_commit::{
    self, BOOLEAN_KINDS, CHECK_KINDS, CHOOSE_EVENTS, COMMIT_EVENTS, INPUT_KINDS, ITEM_KINDS,
    OPTION_KINDS, PICK_EVENTS, PRESS_EVENTS, STOPS_EVENTS, STOPS_GESTURES, STOPS_KINDS,
    TEXT_ENTRY_EVENTS,
};
pub use crate::panel_scope::COLOUR_PANEL;

/// The Align panel's id. Its store scope is where [`EngineHost`] reads the
/// align settings, whichever panel's behavior dispatched the operation.
pub const ALIGN_PANEL: &str = "align_panel_content";

/// Why a behavior did not run. `class` is the `panel_event` field of
/// `jas_last_error_json`, and `detail` its `detail`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub class: &'static str,
    pub detail: String,
}

impl Refusal {
    fn new(class: &'static str, detail: impl Into<String>) -> Self {
        Refusal { class, detail: detail.into() }
    }
}

/// What a behavior that ran changed. Both halves, because a click can move
/// the engine's state and leave the document alone (an Align-To toggle on a
/// closed panel), and that is not "nothing happened".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ran {
    pub doc_changed: bool,
    /// The store read differently after the run: global state, the panel's
    /// own state, a dialog.
    pub state_changed: bool,
}

/// The shell's report of one act on one control.
#[derive(Debug, Clone, PartialEq)]
pub struct UserEvent {
    /// The widget's id. For an event addressed by `path` it is the addressed
    /// node's id once resolved, or the path's JSON when the node has none.
    pub widget: String,
    /// W2b-16: the widget's PLAN path (`[i, j, ...]`), which is how a row under a
    /// `foreach` is addressed. `None` for an event addressed by id.
    pub path: Option<Vec<usize>>,
    pub event: String,
    /// `event.alt` / `event.shift` / `event.meta` / `event.ctrl`, the names the
    /// web click handler gives a behavior's `condition`.
    pub modifiers: Value,
    /// The text a person committed into an input widget (WIDGET_EVENTS.md),
    /// exactly as the shell sent it: `None` when absent. The engine parses it;
    /// the shell never does.
    pub value: Option<Value>,
    /// A `keydown`'s key name (`Enter`, `Escape`, a character), as the shell
    /// sent it: `None` when absent (WIDGET_EVENTS.md, "Typing in a text field").
    pub key: Option<String>,
}

/// Read the shell's event JSON. `event` defaults to `click`, as a behavior's
/// own `event` does; each modifier defaults to `false`.
pub fn parse_event(v: &Value) -> Result<UserEvent, Refusal> {
    let Some(obj) = v.as_object() else {
        return Err(Refusal::new("BadJson", ""));
    };
    let widget = obj.get("widget").and_then(Value::as_str).unwrap_or("");
    // W2b-16: `path` addresses a node by the plan's path scheme. A path that is
    // not a list of non-negative integers addresses nothing.
    let path = match obj.get("path") {
        None | Some(Value::Null) => None,
        Some(Value::Array(a)) => Some(
            a.iter().map(|v| v.as_u64().map(|n| n as usize)).collect::<Option<Vec<_>>>()
                .ok_or_else(|| Refusal::new("MissingTarget", obj["path"].to_string()))?,
        ),
        Some(other) => return Err(Refusal::new("MissingTarget", other.to_string())),
    };
    if widget.is_empty() && path.is_none() {
        return Err(Refusal::new("MissingTarget", ""));
    }
    let event = obj.get("event").and_then(Value::as_str).unwrap_or("click");
    let flag = |k: &str| Value::Bool(obj.get(k).and_then(Value::as_bool).unwrap_or(false));
    Ok(UserEvent {
        widget: match &path {
            Some(p) if widget.is_empty() => serde_json::to_string(p).unwrap_or_default(),
            _ => widget.to_string(),
        },
        path,
        event: event.to_string(),
        modifiers: json!({"alt": flag("alt"), "shift": flag("shift"),
                          "meta": flag("meta"), "ctrl": flag("ctrl")}),
        value: obj.get("value").cloned(),
        key: obj.get("key").and_then(Value::as_str).map(str::to_string),
    })
}

/// The engine's own effects: the ones the web renderer runs outside the
/// effects runner, for the panels wave 2a hosts.
///
/// * `snapshot` opens the transaction (`renderer.rs`, both spellings).
/// * The fourteen Align operations run through `align_host`, the one
///   implementation the web app calls too.
/// * A write to a Stroke render key applies the Stroke panel to the selection
///   through `stroke_host` (A11), the one implementation the web app calls
///   too.
/// * A write to one of the Properties panel's eight fields applies it to the
///   selection through `properties_host` (W2b-5), as the reference's
///   `subscribe_properties_panel` does.
/// * `open_dialog` is NOT claimed: the runner's own arm opens the dialog in
///   the engine's store (the dialog door, design 2026-10-14, which replaced
///   A12's refusal), and the FFI reply names it so a shell can show it.
///
/// * `remove_tab` is claimed and NAMED, not run: the engine owns no tabs (the
///   shell does), so the host records the index in [`EngineHost::removed_tab`]
///   and the FFI reply carries it for the shell to act on (design 2026-10-14
///   §10). Its YAML (`remove_child`, the tab count) is the shell's to do.
/// * the effect `app.close_window` (the `close_window` action's YAML) is
///   claimed and NAMED the same way: the engine owns no window, so the host
///   records it in [`EngineHost::closed_window`] and the reply carries
///   `"close_window": true` (flask STATUS # 298, jas # 299; by effect key
///   since jas row 374, by action name before).
/// * the effect `app.save_all_then_close` is claimed and NAMED the same way:
///   the engine can neither save nor close, so the host records it in
///   [`EngineHost::save_all_then_close`] and the reply carries
///   `"save_all_then_close": true` (jas STATUS # 303). It never sets
///   `closed_window`: the shell closes only after its saves succeed.
/// * the effect `doc.revert` (the `revert` action's YAML, File > Revert) is
///   claimed by a door that lends the engine's saved bytes
///   ([`EngineHost::with_saved_svg`]) and runs the effects' one law
///   (`effects::revert_document`); by effect key since jas row 374, by action
///   name (`JasEngine::revert`) before. Unlent, it is refused by name.
///
/// * `paragraph_justification_confirm` and `paragraph_hyphenation_confirm`
///   are INTERCEPTED, never claimed: the host writes the dialog's values to
///   the selection through `paragraph_host`, then declines, so their YAML
///   (clear the snapshot, close the dialog) runs as always.
/// * `doc.copy_selection_to_clipboard` (Cut's orphan-confirm OK) is claimed
///   and NAMED: the host records the selection's payload in
///   [`EngineHost::clipboard_write`] and the reply carries it for the shell
///   to write to the system clipboard.
/// * `geometry.export_pdf` (Print > Print) is claimed and NAMED: the host
///   records the file name in [`EngineHost::export_pdf`], and the shell saves
///   the bytes `jas_document_pdf` gives.
/// * `delete_selection` is not claimed: its YAML runs (an orphan, read from
///   `active_document.selection_orphan_count`, opens `delete_orphan_confirm`).
///
/// Everything else is declined, so the runner reports it.
#[derive(Default)]
pub struct EngineHost {
    pub artboard_selection: Vec<String>,
    /// The tab a `remove_tab` asked the shell to remove. Set, never appended:
    /// the pre-flight and the real run each record the same index.
    pub removed_tab: Option<i64>,
    /// A `close_window` asked the shell to close the application window.
    pub closed_window: bool,
    /// A `save_all_then_close` asked the shell to save every document, then close.
    pub save_all_then_close: bool,
    /// The payload a `doc.copy_selection_to_clipboard` asked the shell to put
    /// on the system clipboard. Set, never appended, as `removed_tab` is.
    pub clipboard_write: Option<String>,
    /// The file name a `geometry.export_pdf` (Print > Print) asked the shell
    /// to save the document's PDF under. Set, never appended.
    pub export_pdf: Option<String>,
    /// The layout the engine holds, lent for the run, so a `layout:` effect
    /// (Window > Toolbar, the canvas maximize) acts on it. `None`: the engine
    /// holds no layout, and the effect is refused unknown.
    pub layout: Option<crate::workspace::workspace::WorkspaceLayout>,
    /// A `layout:` effect changed [`EngineHost::layout`].
    pub layout_ran: bool,
    /// The name that Save in the dialog `workspace_save_as` was pressed with.
    pub save_layout_as: Option<String>,
    /// The layout as lent, before the pre-flight acted on it
    /// ([`EffectHost::rewind`] restores it for the real run).
    layout_lent: Option<Option<crate::workspace::workspace::WorkspaceLayout>>,
    /// This host claims `start_timer` / `cancel_timer` (finding 1 of the 10-30
    /// sitting). Only a door that hands the timers on to its shell sets it
    /// ([`EngineHost::accepting_timers`]); every other door still refuses the
    /// effects by name rather than dropping a timer nobody will run.
    accepts_timers: bool,
    /// The timer acts this run asked for, in order. Cleared by
    /// [`EffectHost::rewind`], so the pre-flight's copies are not kept.
    pub timers: Vec<TimerOp>,
    /// The panel a panel-menu item's `close_panel` closes, resolved by the
    /// panel-menu door ([`EngineHost::for_panel_menu`]): the panel the item's
    /// params name, else the menu's own, as each panel's `dispatch` closes
    /// its own address on the web and the Mac (row 205).
    pub menu_panel: Option<crate::workspace::workspace::PanelKind>,
    /// What File > Revert returns to, lent by a door that holds it
    /// ([`EngineHost::with_saved_svg`]): `Some(Some(bytes))` the bytes the
    /// document was last opened from or saved as, `Some(None)` a document
    /// never opened or saved. `None`: this door lends no saved version, so
    /// `doc.revert` is refused by name rather than read as "nothing to
    /// revert to" (row 374).
    saved_svg: Option<Option<String>>,
    /// The open documents, lent by a door that holds them ([`EngineHost::with_tabs`]).
    tabs: Option<crate::panel_scope::OpenDocuments>,
    /// A `close_tab` named a document behind that has unsaved changes: it comes
    /// to the front before the question is asked. Set, never appended.
    pub ask_to_close: Option<usize>,
    /// Save in the question at a tab's closing (`save_and_close`): the engine
    /// writes no file, so the shell saves the document in front and then runs
    /// `close_saved_tab`, which leaves the tab open when nothing was saved.
    pub save_then_close_tab: bool,
    /// The Stroke panel's own fields, while a batch runs on the shown ones
    /// ([`EffectHost::batch_starts`]). A field the batch writes leaves this
    /// list, a dash field with the whole pattern: those are then the panel's
    /// own (STROKE.md, "The display side has its own rule").
    own_stroke: Vec<(String, Value)>,
}

/// One timer act a behavior asked for (`start_timer` / `cancel_timer`). The
/// engine holds the pending effects; the shell holds only the clock.
#[derive(Debug, Clone, PartialEq)]
pub enum TimerOp {
    /// Run `effects` after `delay_ms`, unless cancelled first. Starting an id
    /// that is already pending replaces it.
    Start { id: String, delay_ms: u64, effects: Vec<Value> },
    Cancel(String),
}

impl EngineHost {
    /// A host lent the engine's layout, for a run whose `layout:` effects act on it.
    pub fn with_layout(layout: Option<crate::workspace::workspace::WorkspaceLayout>) -> EngineHost {
        EngineHost { layout_lent: Some(layout.clone()), layout, ..Default::default() }
    }

    /// A host that claims `start_timer` / `cancel_timer` and records them in
    /// [`EngineHost::timers`], for a door that passes them on to its shell.
    pub fn accepting_timers() -> EngineHost {
        EngineHost { accepts_timers: true, ..Default::default() }
    }

    /// This host runs a panel-menu item whose Close target is `panel`: a
    /// `close_panel` closes that panel in the lent layout.
    pub fn for_panel_menu(mut self, panel: Option<crate::workspace::workspace::PanelKind>) -> EngineHost {
        self.menu_panel = panel;
        self
    }

    /// This host also claims `start_timer` / `cancel_timer`, as
    /// [`EngineHost::accepting_timers`] does: the panel door lends a layout
    /// AND passes timers on (jas §869 item 5).
    pub fn and_timers(mut self) -> EngineHost {
        self.accepts_timers = true;
        self
    }

    /// This host knows the open documents, so it closes the one a tab's × names
    /// and hands Save at a tab's closing to the shell.
    pub fn with_tabs(mut self, tabs: crate::panel_scope::OpenDocuments) -> EngineHost {
        self.tabs = Some(tabs);
        self
    }

    /// This host claims `doc.revert`, reverting to `saved` (the engine's
    /// `saved_svg`; `None` for a document never opened or saved, which
    /// reverts to nothing).
    pub fn with_saved_svg(mut self, saved: Option<String>) -> EngineHost {
        self.saved_svg = Some(saved);
        self
    }
}

impl EffectHost for EngineHost {
    /// One verb on the lent layout, checked: a verb the runtime refuses (an
    /// unknown verb, a missing field) is refused by name and changes nothing.
    fn layout_op(&mut self, op: &Value) -> Option<Option<Unhandled>> {
        let layout = self.layout.as_mut()?;
        let mut next = layout.clone();
        if !crate::workspace::layout_apply::layout_apply_checked(&mut next, op) {
            let verb = op["op"].as_str().unwrap_or("");
            return Some(Some(Unhandled::UnknownEffect(format!("layout:{verb}"))));
        }
        *layout = next;
        self.layout_ran = true;
        Some(None)
    }

    fn rewind(&mut self) {
        self.timers.clear();
        if let Some(lent) = &self.layout_lent {
            self.layout = lent.clone();
            self.layout_ran = false;
        }
    }

    /// The Stroke panel's fields as SHOWN beside the selection. A press reads
    /// what the panel shows: Swap Arrowheads trades the two ends shown, the
    /// Dashed box writes the opposite of its own look, and a dash edit writes
    /// the whole pattern. A box or an anchors button that is blank starts as
    /// an unpressed one does ([`StrokePanelState::shown`]). A written field
    /// stays (`panel_written`); the batch's end takes the rest back.
    fn batch_starts(&mut self, store: &mut StateStore, model: &Model) {
        let panel = StrokePanelState::from_store(store);
        let mut shown = stroke_host::live_values(model.document(), &panel, model.default_stroke);
        shown.extend(panel.shown(model.document(), model.default_stroke).dash_fields());
        self.own_stroke = store.panel_scope(STROKE_PANEL).into_iter()
            .flat_map(|own| shown.keys().filter_map(|f| own.get(f).map(|v| (f.clone(), v.clone()))))
            .collect();
        for (field, value) in shown {
            store.set_panel(STROKE_PANEL, &field, value);
        }
    }

    fn batch_ends(&mut self, store: &mut StateStore) {
        for (field, value) in std::mem::take(&mut self.own_stroke) {
            store.set_panel(STROKE_PANEL, &field, value);
        }
    }


    fn run(
        &mut self,
        key: &str,
        arg: &Value,
        store: &mut StateStore,
        model: Option<&mut Model>,
    ) -> bool {
        // `start_timer: {id, delay_ms, effects}` and `cancel_timer: <id>`, by
        // the arguments as written (the id is a literal). A malformed one is
        // not claimed, so the runner refuses it by name.
        if self.accepts_timers && key == "start_timer" {
            let id = arg.get("id").and_then(Value::as_str);
            let delay_ms = arg.get("delay_ms").and_then(Value::as_u64);
            let effects = arg.get("effects").and_then(Value::as_array);
            let (Some(id), Some(delay_ms), Some(effects)) = (id, delay_ms, effects) else {
                return false;
            };
            self.timers.push(TimerOp::Start { id: id.to_string(), delay_ms, effects: effects.clone() });
            return true;
        }
        if self.accepts_timers && key == "cancel_timer" {
            let Some(id) = arg.as_str() else { return false };
            self.timers.push(TimerOp::Cancel(id.to_string()));
            return true;
        }
        // Close <panel> from a panel menu (row 205): closed at its address in
        // the lent layout (`op_close_panel`), as each panel's `dispatch`
        // closes its own on the web and the Mac. The argument is the raw
        // `{panel: "param.panel"}` (a host is handed effects unevaluated), so
        // the DOOR resolves the target from the item. Any other `close_panel`
        // stays unclaimed and is refused by name. A panel not in the layout
        // closes nothing.
        if key == "close_panel" {
            use crate::workspace::layout_apply::{find_panel, op_close_panel};
            let (Some(kind), Some(layout)) = (self.menu_panel, self.layout.as_ref()) else { return false };
            let Some(addr) = find_panel(layout, kind) else { return true };
            return matches!(self.layout_op(&op_close_panel(addr)), Some(None));
        }
        // The two window requests (row 374): the engine owns no window and
        // saves no file, so each is NAMED for the shell, as the reference
        // records it on its store. The YAML says which: `close_window` runs
        // `app.close_window`, Save All runs `app.save_all_then_close`, and the
        // second never sets the first. Until row 374 both were matched by
        // ACTION name here, over a YAML that only logged.
        if key == "app.close_window" {
            self.closed_window = true;
            return true;
        }
        if key == "app.save_all_then_close" {
            self.save_all_then_close = true;
            return true;
        }
        // `workspace_save_as`'s Save: the name as typed, for the door to store
        // the arrangement under.
        if key == "save_layout" {
            self.save_layout_as = store.eval_context()["dialog"]["name"].as_str().map(str::to_string);
            return self.save_layout_as.is_some();
        }
        let Some(model) = model else { return false };
        // File > Revert (row 374): the effects' one law over the bytes this
        // door lent. A door that lent none leaves it unclaimed, refused by name.
        if key == "doc.revert" {
            let Some(saved) = &self.saved_svg else { return false };
            crate::interpreter::effects::revert_document(model, saved.as_deref());
            return true;
        }
        if key == "snapshot" {
            model.begin_txn();
            return true;
        }
        // `cut_orphan_confirm_ok`'s copy: the engine owns no system clipboard,
        // so the payload is NAMED for the shell, as `close_window` is.
        if key == "doc.copy_selection_to_clipboard" {
            self.clipboard_write = crate::document::op_apply::selection_clipboard_svg(model.document());
            return true;
        }
        // Print > Print: the engine owns no file system, so the save is NAMED
        // for the shell, with the file name the web downloads under
        // (`filename_hint`, else the document's name as `.pdf`).
        if key == "geometry.export_pdf" {
            let hint = arg.get("filename_hint").and_then(Value::as_str).filter(|s| !s.is_empty());
            self.export_pdf = Some(hint.map(str::to_string)
                .unwrap_or_else(|| crate::geometry::pdf::pdf_filename_for(&model.filename)));
            return true;
        }
        if align_host::hosts(key) {
            // Row 466: writes since the last crossing may have dropped the key.
            align_host::harvest_store_key_object(model, store, ALIGN_PANEL);
            let input = AlignInput::from_panel_state(store, ALIGN_PANEL,
                                                     self.artboard_selection.clone());
            align_host::apply_align_operation(model, key, &input);
            return true;
        }
        // W2b-13: the Boolean panel's 14 keys, with the options the store holds.
        if crate::interpreter::boolean_host::BooleanKey::from_key(key).is_some() {
            let options = crate::interpreter::boolean_host::options_from_store(store);
            let (ran, told) = crate::interpreter::boolean_host::run_and_tell(model, key, &options);
            crate::interpreter::boolean_host::tell(store, model, told);
            return ran;
        }
        // The Boolean panel MENU's Make and Release Compound Shape (row 205):
        // no button names them, so W2b-13's census left them unhosted, and the
        // Windows panel-menu door then refused Make `UnknownEffect` (flask
        // STATUS §986). The web runs the same two `Controller` laws
        // (`renderer.rs`); each action's `snapshot` makes it one undo step.
        if key == "make_compound_shape" {
            use crate::interpreter::boolean_host::{run_and_tell, tell};
            let (_, told) = run_and_tell(model, "boolean_union_compound", &Default::default());
            tell(store, model, told);
            return true;
        }
        if key == "release_compound_shape" {
            crate::document::controller::Controller::release_compound_shape(model);
            return true;
        }
        // Object > Transform > Release Transform, the same class (row 385): the
        // web ran `Controller::release_transform` and the engine refused the
        // verb `UnknownEffect` until the shipped-verb census read it.
        if key == "release_transform" {
            crate::document::controller::Controller::release_transform(model);
            return true;
        }
        // Repeat Boolean Operation: the operation `state.last_boolean_op`
        // names (`union`, `union_compound`, ...), as its `boolean_<op>` key; a
        // null is a no-op. Expand is not repeatable, so `from_key` refuses it
        // here too. Swift's `repeat_boolean_operation` reads the same key.
        // Until 2026-10-25 the engine refused the row (flask STATUS 547 F).
        if key == "repeat_boolean_operation" {
            use crate::interpreter::boolean_host::{options_from_store, run_and_tell, tell, BooleanKey};
            let Some(last) = store.get("last_boolean_op").as_str().map(str::to_string) else {
                return true;
            };
            let op = format!("boolean_{last}");
            if !matches!(BooleanKey::from_key(&op), Some(BooleanKey::Destructive(_) | BooleanKey::Compound(_))) {
                return true;
            }
            let options = options_from_store(store);
            let (_, told) = run_and_tell(model, &op, &options);
            tell(store, model, told);
            return true;
        }
        false
    }

    /// The actions the engine claims or intercepts by name. Since 2026-10-26
    /// none of the Symbols and Concepts panels' verbs is one: each runs its
    /// YAML (`doc.*` effects through `symbols_host`'s op builders), and Delete
    /// Symbol's orphan confirm opens through the runner's `open_dialog` arm.
    fn run_action(
        &mut self,
        action: &str,
        params: &Value,
        store: &mut StateStore,
        model: Option<&mut Model>,
    ) -> Option<Option<Unhandled>> {
        // The paragraph dialogs' OK (PARAGRAPH.md §Justification Dialog,
        // §Hyphenation Dialog): the values are written to the document HERE,
        // through `paragraph_host`, the law the web app calls too, and then
        // the host DECLINES, so the action's YAML still clears the preview
        // snapshot and closes the dialog. That is an INTERCEPT, as the native
        // apps' `apply_dialog_confirm` is: act before the YAML, never instead
        // of it. Until 2026-10-15 OK on the engine closed and wrote nothing.
        if action == "paragraph_justification_confirm" || action == "paragraph_hyphenation_confirm" {
            if let Some(model) = model {
                use crate::interpreter::paragraph_host as ph;
                // A null field is a blank one (the paragraphs differ).
                let get = |k: &str| Some(store.get_dialog(k).clone()).filter(|v| !v.is_null());
                if action == "paragraph_justification_confirm" {
                    ph::apply_justification_dialog(model, &ph::JustificationDialogValues::from_dialog(get));
                } else {
                    ph::apply_hyphenation_dialog(model, &ph::HyphenationDialogValues::from_dialog(get));
                }
            }
            return None;
        }
        // `close_tab` asks `active_document.is_modified`, which is the front
        // one's. For a tab behind the engine answers itself: one without
        // changes goes at once, and the one in front stays; one with changes
        // comes forward first.
        if action == "close_tab" {
            let (Some(tabs), Some(i)) = (&self.tabs, params.get("index").and_then(Value::as_i64)) else { return None };
            let Some((_, modified)) = usize::try_from(i).ok().and_then(|i| tabs.documents.get(i)) else { return None };
            if i == tabs.front { return None; }
            if *modified { self.ask_to_close = Some(i as usize); } else { self.removed_tab = Some(i); }
            return Some(None);
        }
        if action == "save_and_close" && self.tabs.is_some() {
            store.close_dialog();
            self.save_then_close_tab = true;
            return Some(None);
        }
        // An index that is not an integer is declined, so the YAML runs and
        // its `remove_child` refuses by name rather than removing a guess.
        if action == "remove_tab" {
            if let Some(i) = params.get("index").and_then(Value::as_i64) {
                self.removed_tab = Some(i);
                return Some(None);
            }
            return None;
        }
        None
    }

    /// A11: a write to a Stroke render key applies that field of the Stroke
    /// panel, as the store holds it, to the selection. It opens the batch's
    /// transaction as `snapshot` does, so a batch that writes several keys is
    /// ONE undo step, and the runner's owner commits it.
    fn global_written(&mut self, key: &str, store: &mut StateStore, model: Option<&mut Model>) {
        let Some(model) = model else { return };
        // The active colour (`colour_host`, the reference's
        // `subscribe_active_color`): the model's default and the selection.
        if colour_host::ACTIVE_COLOUR_KEYS.contains(&key) {
            if !model.in_txn() {
                model.begin_txn();
            }
            colour_host::apply_active_colour(model, key, store.get(key));
            return;
        }
        // The Gradient panel (`gradient_host`, GRADIENT.md §Fill-type
        // coupling): the selection's own gradient, or the seed when it is
        // solid/none, with the written key applied. A library's tile writes the
        // whole gradient, which the panel shows also where nothing is selected.
        if gradient_host::is_render_key(key) {
            let fill_on_top = store.get("fill_on_top").as_bool().unwrap_or(true);
            let value = store.get(key).clone();
            if !model.in_txn() {
                model.begin_txn();
            }
            gradient_host::apply_render_key(model, fill_on_top, key, &value);
            if let Some(g) = Some(&value).filter(|_| key == gradient_host::VALUE_KEY).and_then(gradient_host::gradient_from_library) {
                for (field, v) in gradient_host::panel_values(&g) {
                    store.set_panel(GRADIENT_PANEL, &field, v);
                }
                let chosen = store.get_panel(GRADIENT_PANEL, "selected_stop_index").as_i64().unwrap_or(-1);
                store.set_panel(GRADIENT_PANEL, "selected_stop_index",
                                serde_json::json!(gradient_host::chosen_stop(chosen, g.stops.len())));
            }
            return;
        }
        // The slider's finished gesture (WIDGET_EVENTS.md §The stops kind): the
        // whole stops list, onto the same base as the keys above.
        if key == gradient_host::STOPS_KEY {
            let fill_on_top = store.get("fill_on_top").as_bool().unwrap_or(true);
            let stops = store.get(key).clone();
            if !model.in_txn() {
                model.begin_txn();
            }
            gradient_host::apply_stops(model, fill_on_top, &stops);
            return;
        }
        // A stop combo (GRADIENT.md STOP_OPACITY_COMBO, STOP_LOCATION_COMBO):
        // the selected stop of the same base, by the stop-edit law, and the
        // selected index follows the stop when a location re-sorts them.
        if let Some(field) = gradient_host::stop_field(key) {
            let fill_on_top = store.get("fill_on_top").as_bool().unwrap_or(true);
            let value = store.get(key).clone();
            let index = gradient_host::stored_stop(store, model.document(), fill_on_top);
            if !model.in_txn() {
                model.begin_txn();
            }
            if let Some(moved) = gradient_host::apply_stop_edit(model, fill_on_top, field, &value, index) {
                store.set_panel(GRADIENT_PANEL, "selected_stop_index", serde_json::json!(moved));
            }
            return;
        }
        // The Location combo with a midpoint selected: the selected pair, by
        // the slider law's drag_midpoint.
        if key == gradient_host::MIDPOINT_KEY {
            let fill_on_top = store.get("fill_on_top").as_bool().unwrap_or(true);
            let value = store.get(key).clone();
            let pair = store.get_panel(GRADIENT_PANEL, "selected_midpoint_index").as_i64().unwrap_or(-1);
            if !model.in_txn() {
                model.begin_txn();
            }
            gradient_host::apply_midpoint_edit(model, fill_on_top, &value, pair);
            return;
        }
        if !stroke_host::is_render_key(key) {
            return;
        }
        if !model.in_txn() {
            model.begin_txn();
        }
        let panel = StrokePanelState::from_store(store);
        stroke_host::apply_stroke_panel_to_selection(model, &panel, key);
    }

    /// W2b-5: a write to a Properties field applies the value the store now
    /// holds, with the panel's constrain lock, to the selection. The panel's
    /// fields are derived for display (`panel_scope::engine_scope`), so the
    /// written value is read once, here, and never shown. The transaction is
    /// opened as `global_written` opens it.
    fn panel_written(&mut self, panel_id: &str, key: &str, store: &mut StateStore,
                     model: Option<&mut Model>) {
        // A written Stroke field is the panel's own from here on. With a dash
        // edit so are the fields of its group as shown, in their globals too,
        // for a blank one would be filled from there
        // (`StrokePanelState::from_store`). The global's own write, which
        // follows, applies them (`global_written`).
        if panel_id == STROKE_PANEL {
            let dash = StrokePanelState::DASH_FIELDS.contains(&key);
            let group = stroke_host::StrokeEditGroup::from_field(key);
            let written = |f: &str| if dash { stroke_host::StrokeEditGroup::from_field(f) == group } else { f == key };
            self.own_stroke.retain(|(f, _)| !written(f));
            if !dash {
                return;
            }
            let held: Vec<_> = store.panel_scope(STROKE_PANEL).into_iter()
                .flat_map(|own| StrokePanelState::DASH_FIELDS.into_iter()
                    .filter(|f| written(f))
                    .filter_map(|f| own.get(f).map(|v| (format!("stroke_{f}"), v.clone()))))
                .collect();
            store.adopt(held);
            return;
        }
        let Some(model) = model else { return };
        if panel_id == PROPERTIES_PANEL && properties_host::is_field_key(key) {
            if !model.in_txn() {
                model.begin_txn();
            }
            let value = store.get_panel(panel_id, key).clone();
            let constrain = store.get_panel(panel_id, "prop_constrain").as_bool().unwrap_or(false);
            properties_host::apply_field(model, key, &value, constrain);
            return;
        }
        // W2b-6: a write to a Character field applies the panel AS THE STORE
        // HOLDS IT to the selection, because the edited field's SIBLINGS decide
        // the write (the three baseline-shift fields share one attribute, the
        // two case toggles share two). That is why this passes the whole store
        // and not one value, unlike Properties directly above.
        if panel_id == CHARACTER_PANEL && character_host::is_field_key(key) {
            if !model.in_txn() {
                model.begin_txn();
            }
            character_host::apply_field(model, store, key);
            return;
        }
        // W2b-7: a write to a Paragraph field applies the panel AS THE STORE
        // HOLDS IT. Like Character this passes the whole store rather than one
        // value, but for a different reason: the paragraph apply is
        // WHOLE-PANEL — every wrapper attribute is written on every call — so
        // `key` decides only WHETHER to write, never what. The panel's two
        // derived predicates (`text_selected`, `area_text_selected`) answer
        // false to `is_field_key` and never open a transaction.
        if panel_id == PARAGRAPH_PANEL && paragraph_host::is_field_key(key) {
            if !model.in_txn() {
                model.begin_txn();
            }
            paragraph_host::apply_field(model, store, key);
            return;
        }
        // W2b-8: the Opacity panel's two inputs write the SAME two element
        // attributes the Properties panel writes, so they run the SAME law.
        // ⛔ There is deliberately no `opacity_host`: `properties_host` already
        // owns `prop_opacity` and `prop_blend`, ungated and engine-reachable,
        // and a second host would be a second copy of two writes. What was
        // missing was never a law — it was this mapping.
        //
        // ⚠️ The units already line up and that is not an accident to rely on
        // silently: `panel.opacity` is PERCENT (the YAML's default is 100) and
        // `properties_host` divides by 100 and clamps. Passing the percent
        // through unconverted is correct, and an arm pins it.
        if panel_id == OPACITY_PANEL {
            if let Some(prop) = properties_host::opacity_prop_key(key) {
                if !model.in_txn() {
                    model.begin_txn();
                }
                let value = store.get_panel(panel_id, key).clone();
                properties_host::apply_field(model, prop, &value, false);
            }
        }
    }
}

/// `<Kind>:<payload>`, the refusal detail for one report item.
fn unhandled_detail(u: &Unhandled) -> String {
    let (kind, payload) = match u {
        Unhandled::UnknownEffect(s) => ("UnknownEffect", s),
        Unhandled::UnknownDocEffect(s) => ("UnknownDocEffect", s),
        Unhandled::NoModel(s) => ("NoModel", s),
        Unhandled::BareString(s) => ("BareString", s),
        Unhandled::NotAnEffect(s) => ("NotAnEffect", s),
        Unhandled::Logged(s) => ("Logged", s),
        Unhandled::UnknownAction(s) => ("UnknownAction", s),
        Unhandled::EmptyAction(s) => ("EmptyAction", s),
        Unhandled::UnknownDialog(s) => ("UnknownDialog", s),
        Unhandled::Dialog(s) => ("Dialog", s),
        Unhandled::NotWritable(s) => ("NotWritable", s),
    };
    format!("{kind}:{payload}")
}

/// The key under which a resolved row scope records the loop variables its
/// path bound (`{"ab": {...}}`), for [`run_batch`]'s context.
const ROW_BINDINGS: &str = "__row_bindings";

/// W2b-16 (A13, D12). The node a plan `path` names, and the scope its behavior
/// runs in, walked from the panel's `content` by the plan's own scheme: a
/// declared child is `children[i]`; at a `foreach`, index `i` is row `i`, whose
/// scope is [`crate::interpreter::foreach::row_scope_where`]'s, one row of the
/// expansion the plan uses (S8), and the walk continues into the `do` template.
///
/// A row index past the rows the foreach expands to is refused `NoRow`; a
/// declared index with no child is `MissingTarget`.
pub(crate) fn resolve_path(content: &Value, path: &[usize], scope: &Value) -> Result<(Value, Value), Refusal> {
    let mut cur = content.clone();
    let mut sc = scope.clone();
    for (depth, &i) in path.iter().enumerate() {
        if let Some(row) = crate::interpreter::foreach::row_scope_where(&cur, &sc, |k, _| k == i) {
            let Some(row) = row else {
                return Err(Refusal::new("NoRow", format!("{:?}", &path[..=depth])));
            };
            // The loop variable this row binds, recorded so the effects runner,
            // whose context is deliberately narrower than the scope, gets it.
            let var = cur["foreach"].get("as").and_then(Value::as_str).unwrap_or("item").to_string();
            let mut bindings = sc.get(ROW_BINDINGS).cloned().unwrap_or_else(|| json!({}));
            bindings[&var] = row[&var].clone();
            sc = row;
            sc[ROW_BINDINGS] = bindings;
            cur = cur["do"].clone();
        } else {
            let Some(child) = cur.get("children").and_then(|c| c.get(i)).cloned() else {
                return Err(Refusal::new("MissingTarget", format!("{:?}", &path[..=depth])));
            };
            cur = child;
        }
    }
    Ok((cur, sc))
}

/// The node whose `context_menu:` a pick at `path` runs: the NEAREST node
/// along the path that declares one (Layers declares it on `lp_tree`, the
/// foreach, not on the row), or the addressed `node` itself when there is no
/// path. The pick and the export (`context_menu_entries`) both use this, so
/// the list a shell draws is the list the pick indexes.
fn context_menu_holder(content: &Value, path: Option<&[usize]>, node: &Value, panel_scope: &Value) -> Option<Value> {
    match path {
        Some(p) => (0..=p.len()).rev().find_map(|k| resolve_path(content, &p[..k], panel_scope).ok()
            .map(|r| r.0).filter(|n| n.get("context_menu").is_some())),
        None => Some(node.clone()).filter(|n| n.get("context_menu").is_some()),
    }
}

/// The entries a shell draws for the context menu at `path` in panel `spec`
/// (row 257): the holder the pick would use, read in the scope at the END of
/// the path (so `node` is the row), each with its index in the declared list.
/// Refuses as the pick would: `NoRow`/`MissingTarget` for a path that names
/// nothing, `NoContextMenu` when no node on it declares a menu.
pub fn context_menu_entries(spec: &Value, path: &[usize], panel_scope: &Value)
    -> Result<Vec<crate::interpreter::row_menu::RowMenuEntry>, Refusal> {
    let canonical = crate::panel_plan::canonical_tabs(spec, panel_scope);
    let content = canonical.get("content").unwrap_or(&Value::Null);
    let (node, scope) = resolve_path(content, path, panel_scope)?;
    let holder = context_menu_holder(content, Some(path), &node, panel_scope)
        .ok_or_else(|| Refusal::new("NoContextMenu", format!("{path:?}")))?;
    let items = holder.get("context_menu").and_then(Value::as_array)
        .ok_or_else(|| Refusal::new("NoContextMenu", format!("{path:?}")))?;
    Ok(crate::interpreter::row_menu::entries(items, &scope))
}

/// The first node with id `widget` under `node`, and whether it sits under a
/// `foreach`. First wins, as `panel_scope::binding_of` has it.
/// The node `widget` names in `spec`'s content, addressed by id (the first
/// match), or `None`.
pub(crate) fn widget_node<'a>(spec: &'a Value, widget: &str) -> Option<&'a Value> {
    find_widget(spec.get("content")?, widget, false).map(|(n, _)| n)
}

/// Row 304: the name a PATH-addressed event carries (in its refusals and its
/// reply): the id the plan carries for the node at the path. A template that
/// reads only the row's own variable is named by its resolution in the row
/// scope the path resolved (ruling 1054); any other keeps its raw name, which
/// is what the plan withholds.
fn event_name(id: &str, row_scope: &Value) -> String {
    if !id.contains("{{") {
        return id.to_string();
    }
    crate::interpreter::foreach::row_id(id, row_scope).unwrap_or_else(|| id.to_string())
}

/// Ruling 1054 condition 2: whether `widget` is what an id template under a
/// `foreach` resolves to: the template's literal parts, in order, around at least
/// one character per `{{...}}`.
fn names_a_row_id(node: &Value, widget: &str, in_foreach: bool) -> bool {
    let under = in_foreach || node.get("foreach").is_some();
    if under {
        if let Some(t) = node.get("id").and_then(Value::as_str) {
            if t.contains("{{") && template_matches(t, widget) {
                return true;
            }
        }
    }
    ["children", "do"].iter().any(|k| match node.get(*k) {
        Some(Value::Array(items)) => items.iter().any(|c| names_a_row_id(c, widget, under)),
        Some(c @ Value::Object(_)) => names_a_row_id(c, widget, under),
        _ => false,
    })
}

/// Also the exactness test's model of a resolved `summary` (panel_plan, row 309a).
pub(crate) fn template_matches(template: &str, s: &str) -> bool {
    let mut lits: Vec<&str> = vec![];
    let mut rest = template;
    while let Some(i) = rest.find("{{") {
        lits.push(&rest[..i]);
        let Some(j) = rest[i..].find("}}") else { return false };
        rest = &rest[i + j + 2..];
    }
    lits.push(rest);
    if lits.len() < 2 || !s.is_ascii() {
        return false;
    }
    let (first, last) = (lits[0], lits[lits.len() - 1]);
    if !s.starts_with(first) || !s.ends_with(last) || s.len() < first.len() + last.len() {
        return false;
    }
    let end = s.len() - last.len();
    let mut pos = first.len();
    for mid in &lits[1..lits.len() - 1] {
        let from = pos + 1;
        if from > end {
            return false;
        }
        match s[from..end].find(mid) {
            Some(k) => pos = from + k + mid.len(),
            None => return false,
        }
    }
    end > pos
}

fn find_widget<'a>(node: &'a Value, widget: &str, in_foreach: bool) -> Option<(&'a Value, bool)> {
    if node.get("id").and_then(Value::as_str) == Some(widget) {
        return Some((node, in_foreach));
    }
    let under = in_foreach || node.get("foreach").is_some();
    for k in ["children", "do"] {
        match node.get(k) {
            Some(Value::Array(items)) => {
                for c in items {
                    if let Some(hit) = find_widget(c, widget, under) {
                        return Some(hit);
                    }
                }
            }
            Some(c @ Value::Object(_)) => {
                if let Some(hit) = find_widget(c, widget, under) {
                    return Some(hit);
                }
            }
            _ => {}
        }
    }
    None
}

/// Whether a widget's `bind.disabled` reads true in `scope`. ONE definition,
/// because two routes refuse a disabled widget: [`run_widget_behavior`] and the
/// colour panel's value commit (`ffi.rs`), which skipped the check until
/// 2026-10-12 and so would have applied a hex typed into a disabled field.
pub fn widget_disabled(node: &Value, scope: &Value) -> bool {
    node.get("bind").and_then(|b| b.get("disabled")).and_then(Value::as_str)
        .is_some_and(|expr| eval(expr, scope).to_bool())
}

/// Run the behavior `ev` names, on panel `panel_id` whose spec is `spec`,
/// with `scope` the engine's scope for that panel. See the module doc for the
/// order of the steps.
#[allow(clippy::too_many_arguments)]
pub fn run_widget_behavior(
    panel_id: &str,
    spec: &Value,
    ev: &UserEvent,
    scope: &Value,
    store: &mut StateStore,
    model: &mut Model,
    actions: &Value,
    dialogs: &Value,
    host: &mut dyn EffectHost,
) -> Result<Ran, Refusal> {
    run_widget_behavior_in(Some(panel_id), spec, ev, scope, store, model, actions, dialogs, host)
}

/// Run the behavior `ev` names on a widget of the OPEN dialog, whose spec is
/// `spec`, with `scope` the engine's scope plus the dialog's own (`dialog.*`,
/// `param.*`). The steps are [`run_widget_behavior`]'s, with the dialog as
/// the widget's owner, as the reference's `widget_event` takes a dialog
/// widget (`panel=None`): a value bind writes `dialog.<ident>` and mirrors no
/// global, and no panel is made active.
#[allow(clippy::too_many_arguments)]
pub fn run_dialog_widget_behavior(
    spec: &Value,
    ev: &UserEvent,
    scope: &Value,
    store: &mut StateStore,
    model: &mut Model,
    actions: &Value,
    dialogs: &Value,
    host: &mut dyn EffectHost,
) -> Result<Ran, Refusal> {
    run_widget_behavior_in(None, spec, ev, scope, store, model, actions, dialogs, host)
}

/// Run a fired timer's stored `effects` in panel `panel_id`'s scope, with the
/// same pre-flight as any behavior: a refusal runs nothing.
#[allow(clippy::too_many_arguments)]
pub fn run_timer_effects(
    panel_id: &str,
    effects: &[Value],
    scope: &Value,
    store: &mut StateStore,
    model: &mut Model,
    actions: &Value,
    dialogs: &Value,
    host: &mut dyn EffectHost,
) -> Result<Ran, Refusal> {
    run_batch(Some(panel_id), effects, json!({}), scope, store, model, actions, dialogs, host)
}

/// The steps both doors share. `panel_id` is the widget's panel, or `None`
/// for a widget of the open dialog.
#[allow(clippy::too_many_arguments)]
fn run_widget_behavior_in(
    panel_id: Option<&str>,
    spec: &Value,
    ev: &UserEvent,
    scope: &Value,
    store: &mut StateStore,
    model: &mut Model,
    actions: &Value,
    dialogs: &Value,
    host: &mut dyn EffectHost,
) -> Result<Ran, Refusal> {
    // A `tabs` node is walked as its strip and its active page, in the scope
    // the plan used, so a path the plan gave names the same node here.
    let canonical = crate::panel_plan::canonical_tabs(spec, scope);
    let spec = &canonical;
    let content = spec.get("content").unwrap_or(&Value::Null);
    // W2b-16: an event addressed by `path` resolves the node AND the row scope
    // it runs in; one addressed by id finds the first node with that id, which
    // under a `foreach` names a template, not a row.
    let panel_scope: &Value = scope;
    let resolved: (Value, Value);
    let (node, scope, ev): (&Value, &Value, std::borrow::Cow<UserEvent>) = match &ev.path {
        Some(path) => {
            resolved = resolve_path(content, path, scope)?;
            let mut named = ev.clone();
            if let Some(id) = resolved.0.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                named.widget = event_name(id, &resolved.1);
            }
            (&resolved.0, &resolved.1, std::borrow::Cow::Owned(named))
        }
        None => {
            let Some((node, in_foreach)) = find_widget(content, &ev.widget, false) else {
                // Ruling 1054 condition 2: a RESOLVED row id is identity, never
                // an address, refused by name as the raw template is.
                if names_a_row_id(content, &ev.widget, false) {
                    return Err(Refusal::new("NotAddressable", ev.widget.clone()));
                }
                return Err(Refusal::new("MissingTarget", ev.widget.clone()));
            };
            if in_foreach {
                return Err(Refusal::new("NotAddressable", ev.widget.clone()));
            }
            (node, scope, std::borrow::Cow::Borrowed(ev))
        }
    };
    let ev: &UserEvent = &ev;
    if widget_disabled(node, scope) {
        return Err(Refusal::new("Disabled", ev.widget.clone()));
    }

    // Design section 8 form 2 (row 139): `event: "context_menu"`, with `value`
    // an item index, runs that item of the `context_menu:` declared on the
    // NEAREST node along the addressed path (Layers declares it on `lp_tree`,
    // the foreach, not on the row), in the scope at the END of the path, so
    // `node` is the row. A separator, an index past the list, or an item whose
    // `enabled_when` fails is refused by name. The action is resolved as a
    // template (`{{…}}`, as a menu label is), and the item's declared params
    // ride in a `dispatch` effect, which the effects runner evaluates exactly
    // as a behaviour's.
    if ev.event == "context_menu" {
        let holder = context_menu_holder(content, ev.path.as_deref(), node, panel_scope)
            .ok_or_else(|| Refusal::new("NoContextMenu", ev.widget.clone()))?;
        let items = holder.get("context_menu").and_then(Value::as_array)
            .ok_or_else(|| Refusal::new("NoContextMenu", ev.widget.clone()))?;
        let at = ev.value.as_ref().and_then(Value::as_u64)
            .ok_or_else(|| Refusal::new("MissingValue", ev.widget.clone()))?;
        let Some(item) = items.get(at as usize).and_then(Value::as_object) else {
            return Err(Refusal::new("NoContextMenuItem", format!("{} {at}", ev.widget)));
        };
        if let Some(cond) = item.get("enabled_when").and_then(Value::as_str) {
            if !eval(cond, scope).to_bool() {
                return Err(Refusal::new("Disabled", format!("{} context_menu {at}", ev.widget)));
            }
        }
        let action = item.get("action").and_then(Value::as_str)
            .map(|a| crate::interpreter::expr::eval_text(a, scope))
            .filter(|a| !a.is_empty())
            .ok_or_else(|| Refusal::new("EmptyBehavior", ev.widget.clone()))?;
        let mut d = Map::new();
        d.insert("action".into(), Value::String(action));
        if let Some(params) = item.get("params") {
            d.insert("params".into(), params.clone());
        }
        let batch = vec![json!({"dispatch": Value::Object(d)})];
        return run_batch(panel_id, &batch, ev.modifiers.clone(), scope, store, model, actions, dialogs, host);
    }

    // The value events (WIDGET_EVENTS.md). A commit on an input kind and a
    // press on a boolean kind follow the contract; every other event on every
    // other kind keeps the click path below.
    let kind = node.get("type").and_then(Value::as_str).unwrap_or("");
    // The colour panel's `panel.*` is the `PanelState` slice, never the store,
    // so the three branches that WRITE a widget's value (a commit, a boolean
    // press, an item pick) refuse it by name. Its value commits go through the
    // slice (`ffi::colour_value_commit`); its clicks run below like any panel's.
    let writes_value = (INPUT_KINDS.contains(&kind) && COMMIT_EVENTS.contains(&ev.event.as_str()))
        || (BOOLEAN_KINDS.contains(&kind) && PRESS_EVENTS.contains(&ev.event.as_str()))
        || ITEM_KINDS.contains(&kind)
        || (CHECK_KINDS.contains(&kind) && PRESS_EVENTS.contains(&ev.event.as_str()))
        || OPTION_KINDS.contains(&kind)
        || ev.event == "input" && writes_at_once(node, spec, panel_id);
    if panel_id == Some(COLOUR_PANEL) && writes_value {
        return Err(Refusal::new("PanelNotHosted", COLOUR_PANEL));
    }
    if ev.event == "input" && writes_at_once(node, spec, panel_id) {
        // The bind alone: the declared behaviors wait for the commit.
        let text = ev.value.as_ref().and_then(Value::as_str).ok_or_else(|| Refusal::new("MissingValue", ev.widget.clone()))?;
        let value = widget_commit::parse_commit_with_ctx(node, text, Some(scope)).ok_or_else(|| Refusal::new("BadValue", ev.widget.clone()))?;
        return run_batch(panel_id, &bind_write(node, spec, panel_id), value_event(ev, value), scope, store, model, actions, dialogs, host);
    }
    if (INPUT_KINDS.contains(&kind) || kind == "page_preview") && COMMIT_EVENTS.contains(&ev.event.as_str()) {
        return commit_value(panel_id, spec, node, ev, scope, store, model, actions, dialogs,
                            host);
    }
    if BOOLEAN_KINDS.contains(&kind) && PRESS_EVENTS.contains(&ev.event.as_str()) {
        return press(panel_id, spec, node, ev, scope, store, model, actions, dialogs, host);
    }
    // EVERY event on an item kind is a pick or a refusal: a dropdown's
    // behaviors read `item`, which only a pick binds.
    if ITEM_KINDS.contains(&kind) {
        return pick(panel_id, node, ev, scope, store, model, actions, dialogs, host);
    }
    if CHECK_KINDS.contains(&kind) && PRESS_EVENTS.contains(&ev.event.as_str()) {
        return check(panel_id, spec, node, ev, scope, store, model, actions, dialogs, host);
    }
    // EVERY event on an option kind is a pick of an option or a refusal.
    if OPTION_KINDS.contains(&kind) {
        return choose(panel_id, spec, node, ev, scope, store, model, actions, dialogs, host);
    }
    // EVERY event on a stops kind is a slider gesture or a refusal.
    if STOPS_KINDS.contains(&kind) {
        return stops_gesture(panel_id, node, ev, scope, store, model, actions, dialogs, host);
    }

    // WIDGET_EVENTS.md, "Typing in a text field": a `text_input`'s `input`,
    // `keydown` and `blur` carry `event.value` (the text) and, on `keydown`
    // only, `event.key`. Without its text, or a keydown without its key, the
    // event is refused before anything runs. Every other event reads the
    // modifiers alone.
    let text_entry = kind == "text_input" && TEXT_ENTRY_EVENTS.contains(&ev.event.as_str());
    let event = if text_entry {
        let text = match &ev.value {
            Some(Value::String(t)) => t.clone(),
            _ => return Err(Refusal::new("MissingValue", ev.widget.clone())),
        };
        let mut event = value_event(ev, Value::String(text));
        if ev.event == "keydown" {
            let Some(key) = &ev.key else {
                return Err(Refusal::new("MissingValue", ev.widget.clone()));
            };
            if let Some(m) = event.as_object_mut() {
                m.insert("key".into(), Value::String(key.clone()));
            }
        }
        event
    } else if let ("drag_end", Some(place @ Value::Number(_))) = (ev.event.as_str(), &ev.value) {
        // Rows that are let go: `event.value` is how many rows stand above the place.
        value_event(ev, place.clone())
    } else {
        ev.modifiers.clone()
    };
    let mut cond_scope = scope.clone();
    if let Some(m) = cond_scope.as_object_mut() {
        m.insert("event".into(), event.clone());
    }
    let mut batch: Vec<Value> = vec![];
    let mut chosen = 0usize;
    let mut declared = 0usize;
    for b in node.get("behavior").and_then(Value::as_array).into_iter().flatten() {
        let on = b.get("event").and_then(Value::as_str).unwrap_or("click");
        // `click_and_wait` is another name of `double_click`, in every app.
        if on != ev.event && !(on == "click_and_wait" && ev.event == "double_click") {
            continue;
        }
        declared += 1;
        let effects = b.get("effects").and_then(Value::as_array);
        let action = b.get("action").and_then(Value::as_str);
        // A body-less entry owns the event (`declared`) but runs nothing and is
        // not chosen (WIDGET_EVENTS.md, "A behavior with no body"), so one beside
        // a bodied entry no longer refuses the event.
        if effects.map_or(true, |e| e.is_empty()) && action.is_none() {
            continue;
        }
        if let Some(cond) = b.get("condition").and_then(Value::as_str) {
            if !eval(cond, &cond_scope).to_bool() {
                continue;
            }
        }
        chosen += 1;
        batch.extend(effects.into_iter().flatten().cloned());
        if let Some(action) = action {
            let mut d = Map::new();
            d.insert("action".into(), Value::String(action.to_string()));
            if let Some(params) = b.get("params") {
                d.insert("params".into(), params.clone());
            }
            batch.push(json!({"dispatch": Value::Object(d)}));
        }
    }
    // SCHEMA.md's `button`/`icon_button` take `action` and `params` on the node
    // itself. WIDGET_EVENTS.md, "Clicking a button": a declared `click`
    // behavior IS the click, even when its condition skips it, so the node's
    // action runs only when none is declared (the reference's `click`, and the
    // web's element renderer). Every shipped node-level action is on a dialog
    // button (67, 2026-10-14), none beside a click behavior (the lint).
    if declared == 0 && ev.event == "click" {
        if let Some(action) = node.get("action").and_then(Value::as_str) {
            let mut d = Map::new();
            d.insert("action".into(), Value::String(action.to_string()));
            if let Some(params) = node.get("params") {
                d.insert("params".into(), params.clone());
            }
            batch.push(json!({"dispatch": Value::Object(d)}));
            chosen = 1;
        }
    }
    if chosen == 0 {
        return Err(Refusal::new("EmptyBehavior", ev.widget.clone()));
    }
    run_batch(panel_id, &batch, event, scope, store, model, actions, dialogs, host)
}

/// Pre-flight `batch` on copies, then run it for real (module doc, steps 4
/// and 5). `event` is what the batch reads as `event.*`. `panel_id` is the
/// panel whose widget ran it, made the ACTIVE panel; `None` for a batch no
/// panel ran (a menu action, [`run_action`]), which leaves the active panel
/// as it was.
#[allow(clippy::too_many_arguments)]
fn run_batch(
    panel_id: Option<&str>,
    batch: &[Value],
    event: Value,
    scope: &Value,
    store: &mut StateStore,
    model: &mut Model,
    actions: &Value,
    dialogs: &Value,
    host: &mut dyn EffectHost,
) -> Result<Ran, Refusal> {
    // The runner reads `state` and `panel` from the STORE, live, so a `set`
    // early in the batch is seen by an expression later in it. The context
    // carries only what the store does not hold.
    let mut ctx = json!({
        "active_document": scope.get("active_document").cloned().unwrap_or(Value::Null),
        "event": event,
        // `preferences.*` is not in the store, so the context carries it, as
        // the web's action context does (`build_appstate_ctx`): the View
        // actions read `preferences.viewport.zoom_step` and `fit_padding_px`.
        "preferences": crate::interpreter::preferences::current(),
    });
    // W2b-16: a row addressed by path carries its loop variables (`ab`,
    // `brush`, ...), which a behavior's params read (`artboard_id: "ab.id"`).
    if let Some(Value::Object(bound)) = scope.get(ROW_BINDINGS) {
        for (k, v) in bound {
            ctx[k] = v.clone();
        }
    }
    // `set_panel_state` writes the ACTIVE panel. It is set on the copy for the
    // pre-flight and on the live store only once the pre-flight passes: a
    // refusal changes nothing, not even which panel is active.
    let mut dry_store = store.clone();
    if panel_id.is_some() { dry_store.set_active_panel(panel_id); }
    let mut dry_model = model.clone();
    host.batch_starts(&mut dry_store, &dry_model);
    let preflight = run_effects_hosted(batch, &ctx, &mut dry_store, Some(&mut dry_model),
                                       Some(actions), Some(dialogs), None, &mut *host);
    if let Some(first) = preflight.unhandled.first() {
        return Err(Refusal::new("PlatformEffect", unhandled_detail(first)));
    }

    host.rewind();
    if panel_id.is_some() { store.set_active_panel(panel_id); }
    let state_before = store.eval_context();
    // Every panel's scope, not only the active one's: a menu dispatch has no
    // active panel, and a write to a panel's own scope (the Color mode) is
    // still a change.
    let panels_before = store.panel_scopes().clone();
    let menu_before = store.pending_menu.clone();
    let model_state_before = model_state(model);
    let generation = model.generation();
    host.batch_starts(store, model);
    let report = run_effects_hosted(batch, &ctx, store, Some(&mut *model), Some(actions),
                                    Some(dialogs), None, &mut *host);
    host.batch_ends(store);
    debug_assert!(report.all_handled(),
                  "the pre-flight passed and the real run did not: {report:?}");
    Ok(Ran {
        doc_changed: model.generation() != generation,
        state_changed: store.eval_context() != state_before
            || *store.panel_scopes() != panels_before
            // A menu the batch asked the shell for (`open_menu`) is an
            // outcome the reply names (`"menu"`), not a no-op.
            || store.pending_menu != menu_before
            || model_state(model) != model_state_before,
    })
}

/// The state a behavior can change that the MODEL holds beside the document:
/// the per-document recent colours (`active_document.recent_colors`) and the
/// new-element defaults (`colour_host`). Neither is the document, so the
/// generation does not see them, and neither is the store. Without this a
/// swatch that only moved the recent strip reported `Unchanged` (2026-10-12,
/// the white swatch on an engine already at white). The Layers isolation stack
/// too (G11, 2026-11-07): it moved to the model (`effects::ISOLATION_STACK`),
/// and Enter Isolation Mode then read as `Unchanged`.
/// The model state outside the document that an event can change, so a write
/// to it is a change. Row 182 (flask §946): the mask preview's Alt-click toggles
/// `mask_isolation_path`, and without it here the door answered `Unchanged`, so
/// a shell that redraws on a change never learned of it. `editing_target` is
/// the plain click's write, counted by the same rule.
type ModelState = (Vec<String>, Option<crate::geometry::element::Fill>,
                   Option<crate::geometry::element::Stroke>, Vec<Vec<usize>>,
                   crate::document::model::EditingTarget, Option<Vec<usize>>);

fn model_state(model: &Model) -> ModelState {
    (model.recent_colors.clone(), model.default_fill, model.default_stroke, model.isolation_stack.clone(),
     model.editing_target.clone(), model.mask_isolation_path.clone())
}

/// A value event's behaviors, in declaration order: each one's effects and
/// then its action, as ONE entry. A `condition` becomes an `if` around its
/// behavior, so it is evaluated when that behavior's turn comes, after the
/// bind write and the behaviors before it, as the reference evaluates it.
/// Returns the batch and how many behaviors the widget DECLARES for `events`.
fn value_behaviors(node: &Value, events: &[&str]) -> (Vec<Value>, usize) {
    let mut batch = vec![];
    let mut declared = 0;
    for b in node.get("behavior").and_then(Value::as_array).into_iter().flatten() {
        let Some(event) = b.get("event").and_then(Value::as_str) else { continue };
        if !events.contains(&event) {
            continue;
        }
        declared += 1;
        let mut body: Vec<Value> = b.get("effects").and_then(Value::as_array)
            .cloned().unwrap_or_default();
        if let Some(action) = b.get("action").and_then(Value::as_str) {
            let mut d = Map::new();
            d.insert("action".into(), Value::String(action.to_string()));
            if let Some(params) = b.get("params") {
                d.insert("params".into(), params.clone());
            }
            body.push(json!({"dispatch": Value::Object(d)}));
        }
        if body.is_empty() {
            // Body-less: it owns the event (`declared`) and runs nothing
            // (WIDGET_EVENTS.md, "A behavior with no body"). The caller's
            // empty batch is then `EmptyBehavior`, the door's `inert`.
            continue;
        }
        match b.get("condition").and_then(Value::as_str) {
            Some(cond) => batch.push(json!({"if": {"condition": cond, "then": body}})),
            None => batch.extend(body),
        }
    }
    (batch, declared)
}

/// Whether the widget writes its value **while a person is still at it**, on the
/// event `input`, before the commit that runs its behaviors (DIALOGS.md, "While
/// fields are edited"; PANELS.md, "Sliders"): in a dialog a slider at every move
/// and a field at every letter, unless what it is bound to has a `set`, which
/// waits for the commit; in the Color panel a slider, whose moves paint.
pub(crate) fn writes_at_once(node: &Value, spec: &Value, panel_id: Option<&str>) -> bool {
    let kind = node["type"].as_str().unwrap_or("");
    let Some((space, key)) = widget_commit::bound_target(node).and_then(widget_commit::writable_target) else { return false };
    match panel_id {
        Some(panel) => panel == COLOUR_PANEL && space == "panel" && kind == "slider",
        None => space == "dialog" && (kind == "slider" || matches!(kind, "number_input" | "text_input")
            && spec["state"][key].get("set").is_none() && spec["state"][key].get("get").is_none()),
    }
}

/// Say `input` among the events of every leaf of `plan` that [`writes_at_once`],
/// so that a shell knows which controls to follow while they are used.
pub(crate) fn tell_what_writes_at_once(plan: &mut Value, spec: &Value, panel_id: Option<&str>, scope: &Value) {
    let canonical = crate::panel_plan::canonical_tabs(spec, scope);
    for leaf in plan["leaves"].as_array_mut().into_iter().flatten() {
        if !matches!(leaf["type"].as_str(), Some("slider" | "number_input" | "text_input")) { continue; }
        let at: Option<Vec<usize>> = leaf["path"].as_array().map(|p| p.iter().filter_map(|i| i.as_u64().map(|i| i as usize)).collect());
        let node = at.and_then(|at| resolve_path(&canonical["content"], &at, scope).ok());
        if node.is_some_and(|(node, _)| writes_at_once(&node, spec, panel_id))
            && let Some(events) = leaf["events"].as_array_mut()
            && !events.iter().any(|e| e == "input")
        {
            events.push("input".into());
        }
    }
}

/// The bind write as effects: the evaluated `event.value` into the widget's
/// own panel, then into the global the panel's `init:` two-way binds that
/// field to; or, for a widget of the open dialog (`panel_id` `None`), into
/// `dialog.<ident>` alone (the reference mirrors a panel field only). Empty
/// when the widget binds nothing its owner writes: a panel widget's
/// `dialog.` bind, or a dialog widget's `panel.` bind.
fn bind_write(node: &Value, spec: &Value, panel_id: Option<&str>) -> Vec<Value> {
    let Some(target) = widget_commit::bound_target(node) else { return vec![] };
    let (panel_id, key) = match (widget_commit::writable_target(target), panel_id) {
        (Some(("panel", key)), Some(panel_id)) => (panel_id, key),
        (Some(("dialog", key)), None) => {
            return vec![json!({"set": {format!("dialog.{key}"): "event.value"}})];
        }
        _ => return vec![],
    };
    let mut out = vec![json!({"set_panel_state": {
        "key": key, "value": "event.value", "panel": panel_id}})];
    if let Some(global) = widget_commit::mirrored_global(spec, key) {
        out.push(json!({"set": {format!("state.{global}"): "event.value"}}));
    }
    out
}

/// Run one workspace ACTION by id, as a menu item runs it: the one-step batch
/// `[{"dispatch": {action, params}}]`, through the same pre-flight and run as
/// a widget's behavior ([`run_batch`]). `panel_id` is the panel a PANEL-menu
/// item belongs to, made active for the run as a widget's click makes its
/// panel active; a menubar item passes `None`. An id the workspace does not
/// define is refused as `UnknownAction` before anything runs, naming it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_action(
    panel_id: Option<&str>,
    action: &str,
    params: Option<&Value>,
    params_are_values: bool,
    scope: &Value,
    store: &mut StateStore,
    model: &mut Model,
    actions: &Value,
    dialogs: &Value,
    host: &mut dyn EffectHost,
) -> Result<Ran, Refusal> {
    if actions.get(action).is_none() {
        return Err(Refusal::new("UnknownAction", action.to_string()));
    }
    let mut d = Map::new();
    d.insert("action".into(), Value::String(action.to_string()));
    // A param the caller leaves out reads the action's declared `default`, as
    // the web's `dispatch_action` merges it: without it, a menu's `zoom_in`
    // read `param.anchor_x` as null and anchored at the corner, not at the -1
    // "viewport centre" sentinel.
    let declared = actions[action].get("params").and_then(Value::as_object);
    let mut merged = None;
    if let Some(ps) = declared.filter(|ps| !ps.is_empty()) {
        let mut m = params.and_then(Value::as_object).cloned().unwrap_or_default();
        for (name, spec) in ps {
            if m.contains_key(name) { continue; }
            // A bare scalar declaration (`n: 3`) is its own default, as Swift's
            // `mergeDeclaredParamDefaults` reads it; a mapping with no `default`
            // contributes nothing.
            let default = match spec.as_object() {
                Some(o) => match o.get("default") { Some(d) => d, None => continue },
                None => spec,
            };
            // Among a menu's EXPRESSION params a string default goes in as a
            // string literal: `'...'`, or `"..."` when it holds `'`. One holding
            // both cannot be written as an expression and is refused by name,
            // never dropped (a dropped default reads null, silently).
            let v = match (default, params.is_some() && !params_are_values) {
                (Value::String(t), true) if !t.contains('\'') => Value::String(format!("'{t}'")),
                (Value::String(t), true) if !t.contains('"') => Value::String(format!("\"{t}\"")),
                (Value::String(_), true) => {
                    return Err(Refusal::new("BadParamDefault", format!("{action}.{name}")));
                }
                (other, _) => other.clone(),
            };
            m.insert(name.clone(), v);
        }
        merged = Some(Value::Object(m));
    }
    // No caller params: the defaults alone are values.
    let (params, params_are_values) = match (&merged, params) {
        (Some(m), None) => (Some(m), true),
        (Some(m), Some(_)) => (Some(m), params_are_values),
        (None, p) => (p, params_are_values),
    };
    // Params a menu's YAML declares are EXPRESSIONS, which the dispatch arm
    // evaluates. Params a CALLER passes are VALUES, as the web's
    // `dispatch_action` takes them: they are bound as `param` directly, so
    // `"1"` stays the string "1" (a layer id) instead of evaluating to 1.
    let mut bound_scope;
    let scope = match params {
        Some(p) if params_are_values => {
            bound_scope = scope.clone();
            let mut bindings = bound_scope.get(ROW_BINDINGS).cloned().unwrap_or_else(|| json!({}));
            bindings["param"] = p.clone();
            bound_scope[ROW_BINDINGS] = bindings;
            &bound_scope
        }
        Some(p) => {
            d.insert("params".into(), p.clone());
            scope
        }
        None => scope,
    };
    let batch = vec![json!({"dispatch": Value::Object(d)})];
    run_batch(panel_id, &batch, json!({}), scope, store, model, actions, dialogs, host)
}

/// `event.*` for a value event: the modifiers, plus `value`.
fn value_event(ev: &UserEvent, value: Value) -> Value {
    let mut event = ev.modifiers.clone();
    if let Some(m) = event.as_object_mut() {
        m.insert("value".into(), value);
    }
    event
}

/// The Color Picker's strip and field (finding 13, step 2b; WIDGET_EVENTS.md
/// §The bound target): a commit writes the PICK, not the point.
pub const PICKER_PICK_KINDS: [&str; 2] = ["color_hue_bar", "color_gradient"];

/// What a strip or field commit writes: each bound expression with the pick
/// for it, rounded half away from zero (`f64::round`). The strip's takes
/// `strip_value(v, max)` of `channel`, the one whose radio is on: on `h` at its
/// `bind.value`, else at `dialog.<channel>`. The field's `bind.saturation` and
/// `bind.brightness` take the two halves of `gradient_sb(u, v)`. `value` is the
/// parsed commit (`v`, or `[u, v]`). A bind the widget does not declare is
/// skipped.
pub fn picker_pick_writes(node: &Value, value: &Value, channel: &str) -> Vec<(String, f64)> {
    use crate::interpreter::color_util::{gradient_sb, strip_value};
    let bind = |key: &str| node.get("bind").and_then(|b| b.get(key)).and_then(Value::as_str).map(str::to_string);
    let picks: Vec<(Option<String>, f64)> = if node.get("type").and_then(Value::as_str) == Some("color_hue_bar") {
        let max = crate::color_picker_picture::channel_max(channel).unwrap_or(0.0);
        let target = bind("value").map(|own| if channel == "h" || !own.starts_with("dialog.") { own } else { format!("dialog.{channel}") });
        vec![(target, strip_value(value.as_f64().unwrap_or(0.0), max))]
    } else {
        let (u, v) = (value[0].as_f64().unwrap_or(0.0), value[1].as_f64().unwrap_or(0.0));
        let (s, b) = gradient_sb(u, v);
        vec![(bind("saturation"), s), (bind("brightness"), b)]
    };
    picks.into_iter().filter_map(|(expr, pick)| expr.map(|e| (e, pick.round()))).collect()
}

/// A commit on an input kind (WIDGET_EVENTS.md, "Committing a value"). The
/// disabled refusal has already run. `MissingValue` for no text (or JSON
/// null), `BadValue` for text the kind refuses or a value that is not text.
/// Then ONE batch: the bind write, then every `commit`/`change` behavior.
/// A widget with neither is refused as `EmptyBehavior` (the contract's
/// `inert`). A Color Picker strip or field (`PICKER_PICK_KINDS`) writes its
/// pick instead of its point; the strip's to the channel whose radio is on
/// (`dialog.radio_channel`, absent meaning h), and a name that is no channel is
/// refused `WrongMode`, naming it.
#[allow(clippy::too_many_arguments)]
fn commit_value(
    panel_id: Option<&str>,
    spec: &Value,
    node: &Value,
    ev: &UserEvent,
    scope: &Value,
    store: &mut StateStore,
    model: &mut Model,
    actions: &Value,
    dialogs: &Value,
    host: &mut dyn EffectHost,
) -> Result<Ran, Refusal> {
    let text = match &ev.value {
        None | Some(Value::Null) => return Err(Refusal::new("MissingValue", ev.widget.clone())),
        Some(Value::String(t)) => t,
        Some(_) => return Err(Refusal::new("BadValue", ev.widget.clone())),
    };
    let text = &widget_commit::arrow_text(node, text, ev.key.as_deref(), Some(scope));
    let Some(value) = widget_commit::parse_commit_with_ctx(node, text, Some(scope)) else {
        return Err(Refusal::new("BadValue", ev.widget.clone()));
    };
    let kind = node.get("type").and_then(Value::as_str).unwrap_or("");
    let mut batch: Vec<Value> = if PICKER_PICK_KINDS.contains(&kind) {
        let channel = crate::color_picker_picture::channel_of(scope);
        if kind == "color_hue_bar" && crate::color_picker_picture::channel_max(&channel).is_none() {
            return Err(Refusal::new("WrongMode", format!("radio_channel={channel}")));
        }
        picker_pick_writes(node, &value, &channel).into_iter()
            .filter_map(|(expr, pick)| match (widget_commit::writable_target(&expr), panel_id) {
                (Some(("dialog", key)), None) => Some(json!({"set": {format!("dialog.{key}"): format!("{pick}")}})),
                _ => None,
            })
            .collect()
    } else {
        bind_write(node, spec, panel_id)
    };
    let (behaviors, _) = value_behaviors(node, &COMMIT_EVENTS);
    batch.extend(behaviors);
    if batch.is_empty() {
        return Err(Refusal::new("EmptyBehavior", ev.widget.clone()));
    }
    run_batch(panel_id, &batch, value_event(ev, value), scope, store, model, actions, dialogs,
              host)
}

/// The suffix of the panel key a slider press snapshots into, beside the
/// bound stops (WIDGET_EVENTS.md §The stops kind; the reference's
/// `widget_event.PRESS_SUFFIX`).
pub const PRESS_SUFFIX: &str = "__press";

/// A gesture on a stops kind (WIDGET_EVENTS.md §The stops kind). The widget's
/// three binds must be `panel.` fields of a panel (`NotWritable`). The current
/// stops and selection are the SCOPE's, which is the selection's gradient
/// (`panel_scope::engine_scope`) except while a press snapshot stands. The
/// step is written to the store; a finished gesture then runs its `commit`
/// behaviors in one batch with `event.value` the new stops.
#[allow(clippy::too_many_arguments)]
fn stops_gesture(
    panel_id: Option<&str>,
    node: &Value,
    ev: &UserEvent,
    scope: &Value,
    store: &mut StateStore,
    model: &mut Model,
    actions: &Value,
    dialogs: &Value,
    host: &mut dyn EffectHost,
) -> Result<Ran, Refusal> {
    let refuse = |class: &'static str| Refusal::new(class, ev.widget.clone());
    let bind = |name: &str| node.get("bind").and_then(|b| b.get(name)).and_then(Value::as_str)
        .and_then(|e| e.strip_prefix("panel.")).filter(|k| !k.is_empty()
            && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
    let (Some(pid), Some(stops_key), Some(stop_key), Some(mid_key)) = (
        panel_id, bind("stops"), bind("selected_stop_index"), bind("selected_midpoint_index"),
    ) else {
        return Err(refuse("NotWritable"));
    };
    let press_key = format!("{stops_key}{PRESS_SUFFIX}");
    let panel = &scope["panel"];
    let index = |k: &str| panel.get(k).and_then(Value::as_i64).unwrap_or(-1);
    let params = ev.value.clone().unwrap_or(Value::Null);
    let snapshot = store.get_panel(pid, &press_key).clone();
    let step = match gradient_host::stops_step(&ev.event, &params, &panel[stops_key], index(stop_key),
                                index(mid_key), &snapshot) {
        Ok(Some(step)) => step,
        Ok(None) => return Err(refuse("EmptyBehavior")),
        Err(class) => return Err(refuse(class)),
    };
    store.set_panel(pid, stops_key, step.stops.clone());
    store.set_panel(pid, stop_key, json!(step.stop));
    store.set_panel(pid, mid_key, json!(step.midpoint));
    if let Some(snap) = step.snapshot {
        store.set_panel(pid, &press_key, snap);
    }
    let wrote = Ran { doc_changed: false, state_changed: true };
    // Which behaviors the step runs: a finished gesture's `commit` ones with
    // the new stops, or a double press's `double_click` ones with the stop's
    // colour (row 198). A release never runs a double_click behavior.
    let (event, value) = match (step.commit, step.double_click) {
        (true, _) => (STOPS_EVENTS[0], step.stops),
        (false, Some(color)) => (STOPS_EVENTS[1], color),
        (false, None) => return Ok(wrote),
    };
    let (batch, _) = value_behaviors(node, &[event]);
    if batch.is_empty() {
        return Ok(wrote);
    }
    // The behaviors read the selection the step just wrote (a double press
    // selects the stop its params name), not the scope's from before it.
    let mut scope = scope.clone();
    if let Some(panel) = scope.get_mut("panel").and_then(Value::as_object_mut) {
        panel.insert(stop_key.to_string(), json!(step.stop));
        panel.insert(mid_key.to_string(), json!(step.midpoint));
    }
    let ran = run_batch(Some(pid), &batch, value_event(ev, value), &scope, store, model,
                        actions, dialogs, host)?;
    Ok(Ran { doc_changed: ran.doc_changed, state_changed: true })
}

/// A press on a boolean kind (WIDGET_EVENTS.md, "Pressing a boolean"). The
/// new value is the negation of the bound expression in the engine's scope.
/// A declared `click`/`change` behavior IS the press, and the bind is not
/// written; otherwise the new value is written. Neither is `EmptyBehavior`.
#[allow(clippy::too_many_arguments)]
fn press(
    panel_id: Option<&str>,
    spec: &Value,
    node: &Value,
    ev: &UserEvent,
    scope: &Value,
    store: &mut StateStore,
    model: &mut Model,
    actions: &Value,
    dialogs: &Value,
    host: &mut dyn EffectHost,
) -> Result<Ran, Refusal> {
    let current = widget_commit::bound_target(node).is_some_and(|e| eval(e, scope).to_bool());
    let value = Value::Bool(!current);
    let (behaviors, declared) = value_behaviors(node, &PRESS_EVENTS);
    let batch = if declared > 0 {
        behaviors
    } else {
        bind_write(node, spec, panel_id)
    };
    if batch.is_empty() {
        return Err(Refusal::new("EmptyBehavior", ev.widget.clone()));
    }
    run_batch(panel_id, &batch, value_event(ev, value), scope, store, model, actions, dialogs,
              host)
}

/// A press on the check kind (WIDGET_EVENTS.md, "Checking a radio"). The
/// disabled refusal has already run. A radio whose bound expression is true
/// is refused as `AlreadyChecked` (the contract's `inert`: a press never
/// unchecks). Otherwise ONE batch: the node's `on_check` effects, which ARE
/// the check, or with none the bind write of `true`; then every declared
/// `click`/`change` behavior. `event.value` is `true`.
#[allow(clippy::too_many_arguments)]
fn check(
    panel_id: Option<&str>,
    spec: &Value,
    node: &Value,
    ev: &UserEvent,
    scope: &Value,
    store: &mut StateStore,
    model: &mut Model,
    actions: &Value,
    dialogs: &Value,
    host: &mut dyn EffectHost,
) -> Result<Ran, Refusal> {
    if widget_commit::bound_target(node).is_some_and(|e| eval(e, scope).to_bool()) {
        return Err(Refusal::new("AlreadyChecked", ev.widget.clone()));
    }
    let mut batch: Vec<Value> = match node.get("on_check").and_then(Value::as_array) {
        Some(effects) if !effects.is_empty() => effects.clone(),
        _ => bind_write(node, spec, panel_id),
    };
    batch.extend(value_behaviors(node, &PRESS_EVENTS).0);
    if batch.is_empty() {
        return Err(Refusal::new("EmptyBehavior", ev.widget.clone()));
    }
    run_batch(panel_id, &batch, value_event(ev, Value::Bool(true)), scope, store, model, actions,
              dialogs, host)
}

/// A pick on the option kind (WIDGET_EVENTS.md, "Picking a radio option").
/// The disabled refusal has already run. `WrongEvent` for an event other than
/// `toggle`; `MissingValue` for no option named; `BadValue` for an id no
/// option declares, or a value that is not text. The option whose id equals
/// the bound value as text ([`option_text`]) is refused as `AlreadyChecked`.
/// Otherwise ONE batch: the bind write of the id, then the `toggle`
/// behaviors, with `event.value` the id.
#[allow(clippy::too_many_arguments)]
fn choose(
    panel_id: Option<&str>,
    spec: &Value,
    node: &Value,
    ev: &UserEvent,
    scope: &Value,
    store: &mut StateStore,
    model: &mut Model,
    actions: &Value,
    dialogs: &Value,
    host: &mut dyn EffectHost,
) -> Result<Ran, Refusal> {
    if !CHOOSE_EVENTS.contains(&ev.event.as_str()) {
        return Err(Refusal::new("WrongEvent", ev.widget.clone()));
    }
    let named = match &ev.value {
        None | Some(Value::Null) => return Err(Refusal::new("MissingValue", ev.widget.clone())),
        Some(Value::String(t)) => t.clone(),
        Some(_) => return Err(Refusal::new("BadValue", ev.widget.clone())),
    };
    let declared = node.get("options").and_then(Value::as_array).into_iter().flatten()
        .any(|o| o.get("id").and_then(Value::as_str) == Some(named.as_str()));
    if !declared {
        return Err(Refusal::new("BadValue", ev.widget.clone()));
    }
    if widget_commit::bound_target(node)
        .is_some_and(|e| option_text(&eval(e, scope)).as_deref() == Some(named.as_str()))
    {
        return Err(Refusal::new("AlreadyChecked", ev.widget.clone()));
    }
    let mut batch = bind_write(node, spec, panel_id);
    batch.extend(value_behaviors(node, &CHOOSE_EVENTS).0);
    if batch.is_empty() {
        return Err(Refusal::new("EmptyBehavior", ev.widget.clone()));
    }
    run_batch(panel_id, &batch, value_event(ev, Value::String(named)), scope, store, model,
              actions, dialogs, host)
}

/// A bound value as the text an option's `id` is compared with: a string as
/// itself, a number by `f64`'s Display (which writes a WHOLE number without
/// its `.0`, so a channel held as 2.0 reads "2"; a mutant adding an explicit
/// whole-number arm survived, 2026-10-15), a bool as `true`/`false`, anything
/// else `None`.
pub(crate) fn option_text(v: &crate::interpreter::expr_types::Value) -> Option<String> {
    use crate::interpreter::expr_types::Value as V;
    match v {
        V::Str(s) => Some(s.clone()),
        V::Bool(b) => Some(b.to_string()),
        V::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// A pick on an item kind (WIDGET_EVENTS.md, "Picking a dropdown item"). The
/// disabled refusal has already run. `WrongEvent` for an event the item kinds
/// do not raise; `MissingValue` for no item named; `BadValue` for a value no
/// declared item carries (a `separator` is not an item) or one that is not
/// text. An `action` item runs its own action; any other item runs the
/// behaviors declared for the event, with `item` bound to the whole declared
/// item and `event.value` to its value. Nothing runs is `EmptyBehavior`.
#[allow(clippy::too_many_arguments)]
fn pick(
    panel_id: Option<&str>,
    node: &Value,
    ev: &UserEvent,
    scope: &Value,
    store: &mut StateStore,
    model: &mut Model,
    actions: &Value,
    dialogs: &Value,
    host: &mut dyn EffectHost,
) -> Result<Ran, Refusal> {
    if !PICK_EVENTS.contains(&ev.event.as_str()) {
        return Err(Refusal::new("WrongEvent", ev.widget.clone()));
    }
    let named = match &ev.value {
        None | Some(Value::Null) => return Err(Refusal::new("MissingValue", ev.widget.clone())),
        Some(Value::String(t)) => t,
        Some(_) => return Err(Refusal::new("BadValue", ev.widget.clone())),
    };
    let Some(item) = node.get("items").and_then(Value::as_array).into_iter().flatten()
        .find(|i| i.is_object() && i.get("value").and_then(Value::as_str) == Some(named.as_str()))
    else {
        return Err(Refusal::new("BadValue", ev.widget.clone()));
    };
    let batch = if item.get("type").and_then(Value::as_str) == Some("action") {
        let Some(action) = item.get("action").and_then(Value::as_str) else {
            return Err(Refusal::new("EmptyBehavior", ev.widget.clone()));
        };
        let mut d = Map::new();
        d.insert("action".into(), Value::String(action.to_string()));
        if let Some(params) = item.get("params") {
            d.insert("params".into(), params.clone());
        }
        vec![json!({"dispatch": Value::Object(d)})]
    } else {
        value_behaviors(node, &[ev.event.as_str()]).0
    };
    if batch.is_empty() {
        return Err(Refusal::new("EmptyBehavior", ev.widget.clone()));
    }
    // Bound as a loop variable is (W2b-16's ROW_BINDINGS), so the batch's
    // params read `item.value` exactly as a row's read `ab.id`.
    let mut item_scope = scope.clone();
    if let Some(m) = item_scope.as_object_mut() {
        let rows = m.entry(ROW_BINDINGS).or_insert_with(|| json!({}));
        if let Some(r) = rows.as_object_mut() {
            r.insert("item".into(), item.clone());
        }
    }
    run_batch(panel_id, &batch, value_event(ev, Value::String(named.clone())), &item_scope,
              store, model, actions, dialogs, host)
}

/// Document fixtures shared by this module's arms and the ABI's. They live in
/// `document::test_fixture`, which every build compiles, so arms in web-free
/// modules outside this ffi-gated one can use them too (W2b-13).
#[cfg(test)]
pub(crate) use crate::document::test_fixture;

#[cfg(test)]
mod tests {

    /// Row 304: a path-addressed event's name. A row's own template resolves;
    /// an outer loop's keeps its raw name (the plan withholds it); a static id
    /// is itself.
    #[test]
    fn a_path_addressed_event_is_named_as_the_plan_names_its_node() {
        use crate::interpreter::foreach::ROW_AS;
        let scope = serde_json::json!({"doc": {"index": 0}, "lib": {"id": "L"}, ROW_AS: "doc"});
        assert_eq!(event_name("canvas_tab_close_{{doc.index}}", &scope), "canvas_tab_close_0");
        assert_eq!(event_name("bp_tile_{{lib.id}}", &scope), "bp_tile_{{lib.id}}");
        assert_eq!(event_name("align_left_button", &scope), "align_left_button");
    }
    use super::test_fixture::{misaligned, model_with, rect};
    use super::*;
    use crate::interpreter::workspace::Workspace;
    use serde_json::json;

    fn click(widget: &str, alt: bool) -> UserEvent {
        parse_event(&json!({"widget": widget, "event": "click", "alt": alt}))
            .expect("a well-formed click parses")
    }

    fn scope_with_selection(n: usize) -> Value {
        json!({"state": {}, "panel": {}, "active_document": {"selection_count": n}})
    }

    fn run(panel: &str, ev: &UserEvent, model: &mut Model, host: &mut dyn EffectHost)
        -> Result<Ran, Refusal>
    {
        let ws = Workspace::load().expect("workspace loads");
        let spec = ws.panel(panel).expect("panel exists");
        let mut store = StateStore::new();
        let n = model.document().selection.len();
        run_widget_behavior(panel, spec, ev, &scope_with_selection(n), &mut store, model,
                            ws.actions(), ws.dialogs(), host)
    }

    /// A host that runs the engine's effects and ALSO claims one more key,
    /// doing nothing with it. Q5's control: the refusal is about the host.
    struct EnginePlus {
        engine: EngineHost,
        extra: &'static str,
        ran_extra: usize,
    }

    impl EffectHost for EnginePlus {
        fn run(&mut self, key: &str, arg: &Value, store: &mut StateStore,
               model: Option<&mut Model>) -> bool {
            if key == self.extra {
                self.ran_extra += 1;
                return true;
            }
            self.engine.run(key, arg, store, model)
        }
    }

    /// W2b-14. `ap_new` on the ENGINE path, over the real compiled panel and
    /// the engine's own scope. Before it the batch refused with
    /// `UnknownDocEffect:doc.create_artboard`: the key lived only in the web's
    /// renderer. The new artboard takes the CURRENT artboard's size, which is
    /// the action's own `width: active_document.current_artboard.width`, so
    /// the arm also needs the scope to carry `current_artboard`.
    #[test]
    fn ap_new_on_the_engine_path_appends_an_artboard_sized_like_the_current_one() {
        let ws = Workspace::load().expect("workspace loads");
        let panel = "artboards_panel_content";
        let spec = ws.panel(panel).expect("the artboards panel");
        // A NON-default size, so a new artboard that fell back to the default
        // could not pass the size check by coincidence.
        let mut doc = crate::document::document::Document::default();
        doc.artboards[0].width = 333.0;
        doc.artboards[0].height = 222.0;
        let mut model = Model::new(doc, None);
        let (w0, h0, id0) = {
            let a = &model.document().artboards[0];
            (a.width, a.height, a.id.clone())
        };
        let control = crate::document::artboard::Artboard::default_with_id("x".into());
        assert_ne!((control.width, control.height), (w0, h0), "the size check would be vacuous");

        let mut store = StateStore::new();
        let slice = crate::panel_scope::PanelState::default();
        for want in [2usize, 3] {
            let scope = crate::panel_scope::engine_scope(&slice, &store, &model, panel);
            let r = run_widget_behavior(panel, spec, &click("ap_new", false), &scope, &mut store,
                                        &mut model, ws.actions(), ws.dialogs(),
                                        &mut EngineHost::default());
            assert!(r.is_ok(), "ap_new #{want}: {r:?}");
            assert_eq!(model.document().artboards.len(), want, "ap_new #{want}");
            let last = model.document().artboards.last().expect("an artboard");
            assert_eq!((last.width, last.height), (w0, h0), "ap_new #{want} took another size");
            assert_ne!(last.id, id0, "ap_new #{want} reused an id");
        }
        let names: std::collections::BTreeSet<&str> =
            model.document().artboards.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names.len(), 3, "three artboards, three names");
        assert!(!model.in_txn(), "a batch left a transaction open");
    }

    /// ⚠️ Until W2b-13 this arm used the Boolean panel's `boolean_union`, the
    /// one real key that was unhosted. The engine hosts it now, so the arm
    /// uses the synthetic panel's `clicks_only`, whose key no host claims.
    #[test]
    fn an_unhosted_key_is_refused_and_the_same_batch_runs_once_a_host_claims_it() {
        let ev = parse_event(&json!({"widget": "clicks_only", "event": "click"})).unwrap();
        let mut model = misaligned(&[0, 1]);
        let json = |m: &Model| crate::geometry::test_json::document_to_test_json(m.document());
        let before = json(&model);
        let scope = json!({"state": {}, "panel": {}, "active_document": {"selection_count": 2}});
        let mut run_with = |host: &mut dyn EffectHost, model: &mut Model| {
            run_widget_behavior("zz_panel", &synthetic_panel(), &ev, &scope,
                                &mut StateStore::new(), model, &synthetic_actions(),
                                &json!({}), host)
        };
        let refused = run_with(&mut EngineHost::default(), &mut model);
        assert_eq!(refused, Err(Refusal { class: "PlatformEffect",
                                          detail: "UnknownEffect:zz_mark".into() }));
        assert_eq!(json(&model), before, "a refused batch changed the document");
        assert!(!model.in_txn(), "a refused batch left a transaction open");

        let mut plus = EnginePlus { engine: EngineHost::default(),
                                    extra: "zz_mark", ran_extra: 0 };
        let ran = run_with(&mut plus, &mut model);
        assert!(ran.is_ok(), "the same batch with the key hosted must run: {ran:?}");
        // Once in the pre-flight and once for real.
        assert_eq!(plus.ran_extra, 2);
        assert!(!model.in_txn(), "the hosted batch left a transaction open");
    }

    /// W2b-13. The ENGINE path reads the Boolean Options from the store. A host
    /// that ignored them would pass every other arm, since no other arm sets
    /// one. The control proves the two settings give different documents, so
    /// the equality means something: two bars end to end leave idle corners.
    #[test]
    fn the_engine_host_applies_the_boolean_options_the_store_holds() {
        use crate::document::controller::{BooleanOptions, Controller};
        let two = || model_with(vec![rect(0.0, 0.0, 10.0, 10.0),
                                     rect(10.0, 0.0, 10.0, 10.0)], &[0, 1]);
        let shape = |m: &Model| {
            let j = crate::geometry::test_json::document_to_test_json(m.document());
            j.split("\"id\":\"").map(|p| p.split_once('"').map_or(p, |(_, r)| r)).collect::<Vec<_>>().join("|")
        };
        let oracle = |remove_redundant_points: bool| {
            let mut m = two();
            let o = BooleanOptions { remove_redundant_points, ..Default::default() };
            m.with_txn(|m| {
                Controller::apply_destructive_boolean(m, "union", &o);
            });
            shape(&m)
        };
        assert_ne!(oracle(true), oracle(false), "the options would be unobservable");

        for on in [true, false] {
            let mut model = two();
            let mut store = StateStore::new();
            store.set("boolean_remove_redundant_points", json!(on));
            let mut host = EngineHost::default();
            assert!(host.run("snapshot", &Value::Null, &mut store, Some(&mut model)));
            assert!(host.run("boolean_union", &Value::Null, &mut store, Some(&mut model)));
            model.commit_txn();
            assert_eq!(shape(&model), oracle(on));
        }
    }

    /// W2b-13. boolean.yaml gives the Union button two click behaviors split
    /// on `event.alt`. The engine hosts both now, so the routing is witnessed
    /// by WHAT HAPPENS: a plain click unions the two squares into one path,
    /// and an alt click makes one live compound shape. A runner that ignored
    /// `condition` would run both behaviors.
    #[test]
    fn a_behavior_condition_routes_on_the_event_modifiers() {
        use crate::geometry::element::Element;
        let kids = |m: &Model| match &m.document().layers[0] {
            Element::Layer(l) => l.children.iter().map(|c| (**c).clone()).collect::<Vec<_>>(),
            _ => vec![],
        };
        let overlapping = || model_with(vec![rect(0.0, 0.0, 10.0, 10.0),
                                             rect(5.0, 5.0, 10.0, 10.0)], &[0, 1]);
        for (alt, want_live) in [(false, 0usize), (true, 1)] {
            let mut model = overlapping();
            let r = run("boolean_panel_content", &click("boolean_union_button", alt),
                        &mut model, &mut EngineHost::default());
            assert!(r.is_ok(), "alt={alt}: {r:?}");
            let k = kids(&model);
            assert_eq!(k.len(), 1, "alt={alt}: two squares become one element: {k:?}");
            let live = k.iter().filter(|e| matches!(e, Element::Live(_))).count();
            assert_eq!(live, want_live, "alt={alt}: the wrong behavior ran");
            assert!(!model.in_txn(), "alt={alt}: a transaction was left open");
            model.undo();
            assert_eq!(kids(&model).len(), 2, "alt={alt}: one undo restores both squares");
        }
    }

    #[test]
    fn an_event_parses_with_its_defaults_and_refuses_without_a_widget() {
        let ev = parse_event(&json!({"widget": "w"})).expect("parses");
        assert_eq!(ev.widget, "w");
        assert_eq!(ev.event, "click", "a behavior's own default event is click");
        assert_eq!(ev.modifiers, json!({"alt": false, "shift": false, "meta": false,
                                        "ctrl": false}));
        let ev = parse_event(&json!({"widget": "w", "event": "double_click", "shift": true}))
            .expect("parses");
        assert_eq!(ev.event, "double_click");
        assert_eq!(ev.modifiers["shift"], json!(true));
        assert_eq!(parse_event(&json!({"event": "click"})),
                   Err(Refusal { class: "MissingTarget", detail: String::new() }));
        assert_eq!(parse_event(&json!(["not", "an", "object"])),
                   Err(Refusal { class: "BadJson", detail: String::new() }));
    }

    #[test]
    fn the_engine_host_runs_a_snapshot_and_the_align_keys_and_declines_the_rest() {
        let mut host = EngineHost::default();
        let mut store = StateStore::new();
        let mut model = misaligned(&[0, 1]);
        assert!(host.run("snapshot", &Value::Null, &mut store, Some(&mut model)));
        assert!(model.in_txn(), "snapshot opens the transaction, as the web path's does");
        assert!(host.run("align_left", &json!(true), &mut store, Some(&mut model)));
        model.commit_txn();
        assert!(model.can_undo(), "the align move landed in the transaction");
        // `boolean_union` sat in this list until W2b-13 hosted it (and the arm
        // below shows it is claimed). `make_compound_shape` sat here too, "a
        // Boolean MENU key no button reaches" (census 2b-iii §3a), until the
        // panel-menu door reached it on Windows (row 205): it is claimed now.
        assert!(host.run("boolean_union", &Value::Null, &mut store, Some(&mut model)));
        assert!(host.run("make_compound_shape", &Value::Null, &mut store, Some(&mut model)));
        assert!(host.run("release_compound_shape", &Value::Null, &mut store, Some(&mut model)));
        for declined in ["set", "doc.snapshot", "zz_planted"] {
            assert!(!host.run(declined, &Value::Null, &mut store, Some(&mut model)),
                    "the engine host claimed {declined}");
            assert_eq!(host.refuse(declined, &Value::Null), None,
                       "the engine host refused {declined}");
        }
    }

    /// THE DIALOG DOOR (it replaces A12, which refused `open_dialog` by name):
    /// the engine host neither refuses nor claims `open_dialog`, in either of
    /// the argument's spellings, so the runner's own arm opens the dialog in
    /// the engine's store, as the reference's does.
    #[test]
    fn the_engine_host_lets_the_runner_open_a_dialog() {
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        let dialogs = ws.data()["dialogs"].clone();
        for arg in [json!({"id": "boolean_options", "params": {}}), json!("boolean_options")] {
            let mut host = EngineHost::default();
            let mut store = StateStore::new();
            let mut model = misaligned(&[0]);
            assert_eq!(host.refuse("open_dialog", &arg), None, "{arg}");
            assert!(!host.run("open_dialog", &arg, &mut store, Some(&mut model)), "{arg}");
            let report = run_effects_hosted(&[json!({"open_dialog": arg})], &json!({}), &mut store,
                                            Some(&mut model), None, Some(&dialogs), None, &mut host);
            assert!(report.all_handled(), "{report:?}");
            assert_eq!(store.dialog_id(), Some("boolean_options"));
        }
    }

    /// Every report kind gets its own name in a refusal. The second method is
    /// the variant's `Debug` name, so a swapped or shared arm reds.
    #[test]
    fn a_refusal_names_every_report_kind() {
        let all = [
            Unhandled::UnknownEffect("k".into()),
            Unhandled::UnknownDocEffect("k".into()),
            Unhandled::NoModel("k".into()),
            Unhandled::BareString("k".into()),
            Unhandled::NotAnEffect("k".into()),
            Unhandled::Logged("k".into()),
            Unhandled::UnknownAction("k".into()),
            Unhandled::EmptyAction("k".into()),
            Unhandled::UnknownDialog("k".into()),
            Unhandled::Dialog("k".into()),
        ];
        let mut names = vec![];
        for u in &all {
            let debug = format!("{u:?}");
            let kind = debug.split('(').next().unwrap();
            assert_eq!(unhandled_detail(u), format!("{kind}:k"));
            names.push(kind.to_string());
        }
        // `dedup` removes only ADJACENT repeats, so sort first.
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all.len(), "two kinds share a name");
    }

    /// A synthetic panel: one widget per property the real panels cannot
    /// reach. `zz_mark` is claimed by the test host below, which counts it.
    fn synthetic_panel() -> Value {
        json!({"content": {"type": "container", "id": "root", "children": [
            {"id": "edits_first", "type": "icon_button", "behavior": [{"event": "click", "effects": [
                "snapshot",
                {"doc.clear_selection": {}},
                {"zz_first": true},
                {"zz_second": true},
            ]}]},
            {"id": "reads_live", "type": "icon_button", "behavior": [{"event": "click", "effects": [
                {"set_panel_state": {"key": "x", "value": "1"}},
                {"if": {"condition": "panel.x == 1 and active_document.selection_count == 2",
                        "then": [{"zz_mark": true}]}},
            ]}]},
            {"id": "clicks_only", "type": "icon_button", "behavior": [
                {"event": "click", "effects": [{"zz_mark": true}]},
            ]},
            {"id": "acts_with_params", "type": "icon_button", "behavior": [
                {"event": "click", "action": "zz_take", "params": {"target": "artboard"}},
            ]},
            {"id": "strokes_twice", "type": "icon_button", "behavior": [{"event": "click", "effects": [
                {"set": {"stroke_cap": "\"round\""}},
                {"set": {"stroke_join": "\"bevel\""}},
            ]}]},
            {"id": "strokes_then_refused", "type": "icon_button", "behavior": [{"event": "click", "effects": [
                {"set": {"stroke_cap": "\"round\""}},
                {"zz_first": true},
            ]}]},
        ]}})
    }

    fn synthetic_actions() -> Value {
        json!({"zz_take": {"effects": [
            {"set_panel_state": {"key": "got", "value": "param.target"}},
        ]}})
    }

    /// An action's declared string DEFAULT reaches the action through a menu's
    /// expression params whatever quote it holds (#759's review nit, 10-29):
    /// one holding `'` is quoted with `"`, where it was SILENTLY dropped and
    /// the param read null; one holding both quotes cannot be written as an
    /// expression and is refused by name. A bare-scalar declaration is its own
    /// default, as Swift's `mergeDeclaredParamDefaults` reads it.
    #[test]
    fn an_actions_string_default_reaches_it_whatever_quote_it_holds() {
        let actions = json!({
            "say": {"params": {"text": {"type": "string", "default": "it's"}},
                    "effects": [{"set": {"said": "param.text"}}]},
            "both": {"params": {"text": {"type": "string", "default": "it's \"x\""}},
                     "effects": [{"set": {"said": "param.text"}}]},
            "bare": {"params": {"n": 3}, "effects": [{"set": {"said": "param.n"}}]},
        });
        let go = |action: &str, store: &mut StateStore| {
            // A menu's params are EXPRESSIONS (`params_are_values` false).
            run_action(None, action, Some(&json!({})), false, &json!({"state": {}, "panel": {}}),
                       store, &mut Model::default(), &actions, &json!({}), &mut EngineHost::default())
        };
        let mut store = StateStore::new();
        assert!(go("say", &mut store).is_ok());
        assert_eq!(store.get("said"), &json!("it's"), "a default holding ' is quoted with \"");
        let mut store = StateStore::new();
        assert_eq!(go("both", &mut store).err().map(|r| (r.class, r.detail)),
                   Some(("BadParamDefault", "both.text".to_string())), "both quotes: refused by name");
        assert_eq!(store.get("said"), &Value::Null, "a refusal runs nothing");
        let mut store = StateStore::new();
        assert!(go("bare", &mut store).is_ok());
        assert_eq!(store.get("said"), &json!(3), "a bare scalar declaration is the default");
    }

    struct MarkHost {
        engine: EngineHost,
        marks: usize,
    }

    impl EffectHost for MarkHost {
        fn run(&mut self, key: &str, arg: &Value, store: &mut StateStore,
               model: Option<&mut Model>) -> bool {
            if key == "zz_mark" {
                self.marks += 1;
                return true;
            }
            self.engine.run(key, arg, store, model)
        }
        fn global_written(&mut self, key: &str, store: &mut StateStore, model: Option<&mut Model>) {
            self.engine.global_written(key, store, model)
        }
    }

    fn run_synthetic(widget: &str, event: &str, model: &mut Model, store: &mut StateStore,
                     host: &mut MarkHost) -> Result<Ran, Refusal> {
        let ev = parse_event(&json!({"widget": widget, "event": event})).unwrap();
        let scope = json!({"state": {}, "panel": {},
                           "active_document": {"selection_count": model.document().selection.len()}});
        run_widget_behavior("zz_panel", &synthetic_panel(), &ev, &scope, store, model,
                            &synthetic_actions(), &json!({}), host)
    }

    /// WIDGET_EVENTS.md, "Typing in a text field" (STATUS-jas item 40): a
    /// `text_input`'s `keydown` carries `event.key` and `event.value` (the
    /// text), `blur` and `input` carry `event.value` and no key; only the
    /// event's own behaviors run; a keydown with no key or any of the three
    /// with no text is `MissingValue`. The reference's `TestTextEntry`.
    #[test]
    fn a_text_field_carries_its_key_and_its_text() {
        let spec = json!({"content": {"type": "container", "id": "root", "children": [
            {"id": "f", "type": "text_input", "bind": {"value": "panel.name"}, "behavior": [
                {"event": "keydown", "condition": "event.key == 'Enter'",
                 "effects": [{"set": {"confirmed": "event.value"}}]},
                {"event": "keydown", "condition": "event.key == 'Escape'",
                 "effects": [{"set": {"cancelled": "true"}}]},
                {"event": "blur", "effects": [{"set": {"blurred": "event.value", "blur_key": "event.key"}}]},
                {"event": "input", "effects": [{"set": {"typed": "event.value"}}]},
            ]}]}});
        let go = |ev: Value, store: &mut StateStore| {
            let ev = parse_event(&ev).unwrap();
            run_widget_behavior("zz_panel", &spec, &ev, &json!({"state": {}, "panel": {}}),
                                store, &mut Model::default(), &json!({}), &json!({}),
                                &mut EngineHost::default())
        };
        let mut store = StateStore::new();
        assert!(go(json!({"widget": "f", "event": "keydown", "key": "Enter", "value": "Sun"}), &mut store).is_ok());
        assert_eq!((store.get("confirmed"), store.get("cancelled")), (&json!("Sun"), &Value::Null));
        assert!(go(json!({"widget": "f", "event": "keydown", "key": "Escape", "value": "x"}), &mut store).is_ok());
        assert_eq!(store.get("cancelled"), &json!(true));
        assert!(go(json!({"widget": "f", "event": "blur", "key": "Enter", "value": "Sun"}), &mut store).is_ok());
        assert_eq!((store.get("blurred"), store.get("blur_key")), (&json!("Sun"), &Value::Null),
                   "a key rides on keydown only");
        assert!(go(json!({"widget": "f", "event": "input", "value": "S"}), &mut store).is_ok());
        assert_eq!(store.get("typed"), &json!("S"));

        let class = |ev: Value| go(ev, &mut StateStore::new()).err().map(|r| r.class);
        assert_eq!(class(json!({"widget": "f", "event": "keydown", "value": "x"})), Some("MissingValue"),
                   "a keydown names its key");
        assert_eq!(class(json!({"widget": "f", "event": "blur"})), Some("MissingValue"));
        assert_eq!(class(json!({"widget": "f", "event": "keydown", "key": "n", "value": "Su"})),
                   Some("EmptyBehavior"), "another key runs nothing");
    }

    /// WIDGET_EVENTS.md, "Clicking a button": a declared `click` behavior IS
    /// the click, so a node-level `action` never runs beside it, even when
    /// every behavior's condition is false (the reference's `click`; the web
    /// renderer agrees). With no click behavior declared, the action runs.
    #[test]
    fn a_declared_click_behavior_owns_the_click_even_when_skipped() {
        let spec = |behavior: Value| json!({"content": {"type": "container", "id": "root",
            "children": [{"id": "b", "type": "button", "action": "rec", "behavior": behavior}]}});
        let actions = json!({"rec": {"effects": [{"set": {"hit": "true"}}]}});
        let run = |behavior: Value, store: &mut StateStore| {
            let ev = parse_event(&json!({"widget": "b", "event": "click"})).unwrap();
            let mut model = Model::default();
            run_widget_behavior("zz_panel", &spec(behavior), &ev,
                                &json!({"state": {}, "panel": {}}), store, &mut model,
                                &actions, &json!({}), &mut EngineHost::default())
        };
        let mut store = StateStore::new();
        store.init_panel("zz_panel", std::collections::HashMap::new());
        let skipped = json!([{"event": "click", "condition": "false",
                              "effects": [{"set": {"other": "true"}}]}]);
        assert_eq!(run(skipped, &mut store).unwrap_err(), Refusal::new("EmptyBehavior", "b"));
        assert_eq!(store.get("hit"), &Value::Null, "the node action did not run");
        let held = json!([{"event": "mouse_down", "effects": [{"set": {"other": "true"}}]}]);
        assert!(run(held, &mut store).is_ok(), "the control: a mouse_down is not a click");
        assert_eq!(store.get("hit"), &json!(true));
    }

    /// WIDGET_EVENTS.md, "A behavior with no body" (STATUS-jas row 138): an
    /// entry with no `action` and no non-empty `effects` runs nothing and is
    /// not counted, but still owns its event. Alone it is `EmptyBehavior` (the
    /// door's `inert`) and the node action does not run. Beside an entry with
    /// a body it is skipped, and does not refuse the event.
    #[test]
    fn a_bodyless_click_entry_owns_the_click_and_is_skipped_beside_a_bodied_one() {
        let spec = |behavior: Value| json!({"content": {"type": "container", "id": "root",
            "children": [{"id": "b", "type": "button", "action": "rec", "behavior": behavior}]}});
        let actions = json!({"rec": {"effects": [{"set": {"hit": "true"}}]}});
        let run = |behavior: Value, store: &mut StateStore| {
            let ev = parse_event(&json!({"widget": "b", "event": "click"})).unwrap();
            let mut model = Model::default();
            run_widget_behavior("zz_panel", &spec(behavior), &ev,
                                &json!({"state": {}, "panel": {}}), store, &mut model,
                                &actions, &json!({}), &mut EngineHost::default())
        };
        let mut store = StateStore::new();
        store.init_panel("zz_panel", std::collections::HashMap::new());
        let alone = json!([{"event": "click", "description": "the shell does it"}]);
        assert_eq!(run(alone, &mut store).unwrap_err(), Refusal::new("EmptyBehavior", "b"));
        let empty = json!([{"event": "click", "effects": []}]);
        assert_eq!(run(empty, &mut store).unwrap_err(), Refusal::new("EmptyBehavior", "b"));
        assert_eq!(store.get("hit"), &Value::Null, "the node action did not run");
        let beside = json!([{"event": "click", "description": "the shell does it"},
                            {"event": "click", "effects": [{"set": {"other": "true"}}]}]);
        assert!(run(beside, &mut store).is_ok(), "the bodied sibling runs");
        assert_eq!(store.get("other"), &json!(true));
        assert_eq!(store.get("hit"), &Value::Null, "and the node action still does not");
    }

    /// A pick's item list may carry bare `separator` strings, as `options`
    /// do, and one is never an item. The shipped filter declares none, so
    /// the door test's separator row cannot witness this: it is `BadValue`
    /// there because no item has that value at all.
    #[test]
    fn a_separator_in_a_dropdowns_items_is_never_picked() {
        let spec = json!({"content": {"type": "container", "id": "root", "children": [
            {"id": "dd", "type": "dropdown",
             "items": ["separator", {"label": "A", "value": "a", "type": "toggle"}],
             "behavior": [{"event": "toggle", "effects": [{"set_panel_state": {"key": "x", "value": "item.value"}}]}]}
        ]}});
        let run = |value: &str, store: &mut StateStore| {
            let ev = parse_event(&json!({"widget": "dd", "event": "toggle", "value": value})).unwrap();
            let mut model = Model::default();
            run_widget_behavior("zz_panel", &spec, &ev, &json!({"state": {}, "panel": {}}), store,
                                &mut model, &json!({}), &json!({}), &mut EngineHost::default())
        };
        let mut store = StateStore::new();
        store.init_panel("zz_panel", std::collections::HashMap::new());
        assert_eq!(run("separator", &mut store).unwrap_err(), Refusal::new("BadValue", "dd"));
        assert!(run("a", &mut store).is_ok(), "the control: a declared item IS picked");
        assert_eq!(store.get_panel("zz_panel", "x"), &json!("a"));
    }

    /// Q5 where it is hardest: the batch EDITS the document before the effect
    /// the engine cannot run. Nothing reaches the live model, and the refusal
    /// names the FIRST unhosted effect.
    #[test]
    fn a_refused_batch_that_edits_first_leaves_the_model_untouched() {
        let mut model = misaligned(&[0, 1]);
        let mut store = StateStore::new();
        let mut host = MarkHost { engine: EngineHost::default(), marks: 0 };
        let generation = model.generation();
        let r = run_synthetic("edits_first", "click", &mut model, &mut store, &mut host);
        assert_eq!(r, Err(Refusal::new("PlatformEffect", "UnknownEffect:zz_first")));
        assert_eq!(model.document().selection.len(), 2, "the dry run's edit reached the model");
        assert_eq!(model.generation(), generation);
        assert!(!model.in_txn());
    }

    /// A stroked selection: `misaligned`'s rects, each given a 2pt butt/miter
    /// stroke, and that stroke as the default to build on.
    fn stroked(selected: &[usize]) -> Model {
        use crate::geometry::element::{Color, Element, Stroke};
        let stroke = Stroke::new(Color::BLACK, 2.0);
        let rects = [rect(10.0, 0.0, 5.0, 5.0), rect(40.0, 20.0, 5.0, 5.0)]
            .into_iter()
            .map(|el| match el {
                Element::Rect(mut r) => {
                    r.stroke = Some(stroke);
                    Element::Rect(r)
                }
                other => other,
            })
            .collect();
        let mut model = model_with(rects, selected);
        model.default_stroke = Some(stroke);
        model
    }

    /// **A Properties write named by the SHORT kind reaches the selection.**
    /// The store keys the scope by the content id, and reports the write the
    /// same way, so the host's content-id match sees `panel: properties` too.
    #[test]
    fn a_short_named_properties_write_reaches_the_selection() {
        let mut model = model_with(vec![rect(10.0, 0.0, 5.0, 5.0)], &[0]);
        let mut store = StateStore::new();
        store.init_panel(PROPERTIES_PANEL, std::collections::HashMap::new());
        let mut host = EngineHost::default();
        let batch = [json!({"set_panel_state": {"panel": "properties", "key": "prop_x", "value": "40"}})];
        let report = run_effects_hosted(&batch, &json!({}), &mut store, Some(&mut model), None,
                                        None, None, &mut host);
        assert!(report.unhandled.is_empty(), "{report:?}");
        assert_eq!(store.get_panel(PROPERTIES_PANEL, "prop_x"), &json!(40));
        let x = crate::document::evaluated_bounds::selection_evaluated_bounds(model.document()).0;
        assert_eq!(x, 40.0, "the write landed in the store and did not reach the selection");
    }

    fn caps_and_joins(model: &Model) -> Vec<String> {
        let doc = model.document();
        (0..2).map(|i| {
            let s = doc.get_element(&vec![0usize, i]).unwrap().stroke().cloned().unwrap();
            format!("{:?}/{:?}", s.linecap, s.linejoin)
        }).collect()
    }

    /// **A11 in the engine host.** A render-key write reaches the SELECTION
    /// only, in ONE undo step however many keys the batch writes; the
    /// unselected element is untouched.
    #[test]
    fn a_stroke_render_key_write_reaches_the_selection_in_one_step() {
        let mut model = stroked(&[0]);
        let mut store = StateStore::new();
        let mut host = MarkHost { engine: EngineHost::default(), marks: 0 };
        let r = run_synthetic("strokes_twice", "click", &mut model, &mut store, &mut host);
        assert_eq!(r, Ok(Ran { doc_changed: true, state_changed: true }));
        assert_eq!(caps_and_joins(&model), vec!["Round/Bevel", "Butt/Miter"]);
        assert!(!model.in_txn(), "the batch left its transaction open");
        model.undo();
        assert_eq!(caps_and_joins(&model), vec!["Butt/Miter", "Butt/Miter"]);
        assert!(!model.can_undo(), "two render keys took two undo steps");
    }

    /// The pre-flight covers the stroke write: the dry run applies the cap to
    /// the COPY, the batch is refused, and the live selection keeps its cap.
    #[test]
    fn a_refused_batch_that_strokes_first_leaves_the_selection_untouched() {
        let mut model = stroked(&[0, 1]);
        let mut store = StateStore::new();
        let mut host = MarkHost { engine: EngineHost::default(), marks: 0 };
        let generation = model.generation();
        let r = run_synthetic("strokes_then_refused", "click", &mut model, &mut store, &mut host);
        assert_eq!(r, Err(Refusal::new("PlatformEffect", "UnknownEffect:zz_first")));
        assert_eq!(model.generation(), generation);
        assert_eq!(caps_and_joins(&model), vec!["Butt/Miter", "Butt/Miter"]);
        assert!(!model.in_txn());
        // The control: the same cap write, unrefused, reaches the live model.
        let r = run_synthetic("strokes_twice", "click", &mut model, &mut store, &mut host);
        assert_eq!(r, Ok(Ran { doc_changed: true, state_changed: true }));
        assert_eq!(caps_and_joins(&model), vec!["Round/Bevel", "Round/Bevel"]);
    }

    /// The engine host's A11 arm, called directly: a render key applies the
    /// store's panel to the selection and opens the transaction as
    /// `snapshot` does; any other global, and a call with no model, does
    /// nothing.
    #[test]
    fn the_engine_host_applies_a_render_key_and_ignores_other_globals() {
        let mut host = EngineHost::default();
        let mut model = stroked(&[0, 1]);
        let mut store = StateStore::new();
        store.set("stroke_cap", json!("square"));
        // `fill_color` was in this list until 2026-10-12, which pinned the
        // engine's missing active-colour law (`colour_host`); it has its own
        // arm below.
        for other in ["stroke_link_arrowhead_scale", "cap"] {
            host.global_written(other, &mut store, Some(&mut model));
            assert!(!model.in_txn(), "{other} opened a transaction");
        }
        host.global_written("stroke_cap", &mut store, None);
        assert_eq!(caps_and_joins(&model), vec!["Butt/Miter", "Butt/Miter"]);
        host.global_written("stroke_cap", &mut store, Some(&mut model));
        assert!(model.in_txn(), "the apply opened the batch's transaction");
        model.commit_txn();
        assert!(model.can_undo());
        assert_eq!(caps_and_joins(&model), vec!["Square/Miter", "Square/Miter"]);
    }

    /// The engine host's stop arm, called directly: a location that crosses
    /// the right neighbour re-sorts the selected rect's stops by the
    /// stop-edit law, and the panel's selected index follows the moved stop
    /// (0 -> 1). The corpus pins the law; this pins the index write-back.
    #[test]
    fn the_engine_host_edits_the_selected_stop_and_the_index_follows_it() {
        use crate::geometry::element::{Color, Gradient, GradientStop};
        let stop = |c: Color, l: f64| GradientStop { color: c, opacity: 100.0, location: l, midpoint_to_next: 50.0 };
        let red = Color::from_hex("#ff0000").unwrap();
        let three = vec![stop(red, 0.0), stop(Color::BLACK, 50.0), stop(Color::WHITE, 100.0)];
        let mut host = EngineHost::default();
        let mut model = misaligned(&[0]);
        gradient_host::apply_gradient_to_selection(&mut model, true,
            Gradient { stops: three, ..Gradient::default() });
        let mut store = StateStore::new();
        store.init_panel(GRADIENT_PANEL, [("selected_stop_index".to_string(), json!(0))].into_iter().collect());
        store.set("gradient_stop_location", json!(70));
        host.global_written("gradient_stop_location", &mut store, Some(&mut model));
        assert!(model.in_txn(), "the apply opened the batch's transaction");
        model.commit_txn();
        let g = model.document().layers[0].children().unwrap()[0].fill_gradient().cloned()
            .expect("the selected rect keeps a gradient");
        let order: Vec<(Option<Color>, f64)> = g.stops.iter().map(|s| (Some(s.color), s.location)).collect();
        assert_eq!(order, vec![(Some(Color::BLACK), 50.0), (Some(red), 70.0), (Some(Color::WHITE), 100.0)]);
        assert_eq!(store.get_panel(GRADIENT_PANEL, "selected_stop_index"), &json!(1));
        // A chosen stop that this gradient does not have, left by a longer one,
        // is the first (GRADIENT.md §Selection model).
        store.set_panel(GRADIENT_PANEL, "selected_stop_index", json!(4));
        store.set("gradient_stop_opacity", json!(35));
        host.global_written("gradient_stop_opacity", &mut store, Some(&mut model));
        let g = model.document().layers[0].children().unwrap()[0].fill_gradient().cloned().unwrap();
        assert_eq!(g.stops.iter().map(|s| s.opacity).collect::<Vec<_>>(), [35.0, 100.0, 100.0]);
        assert_eq!(store.get_panel(GRADIENT_PANEL, "selected_stop_index"), &json!(0));
        // So also when a library's tile puts a shorter gradient in its place.
        store.set_panel(GRADIENT_PANEL, "selected_stop_index", json!(2));
        store.set("gradient_value", json!({"type": "linear", "stops": [
            {"color": "#ff0000", "opacity": 100, "location": 0}, {"color": "#0000ff", "opacity": 100, "location": 100}]}));
        host.global_written("gradient_value", &mut store, Some(&mut model));
        assert_eq!(store.get_panel(GRADIENT_PANEL, "selected_stop_index"), &json!(0));
        let g = model.document().layers[0].children().unwrap()[0].fill_gradient().cloned().unwrap();
        assert_eq!(g.stops.len(), 2);
        // A refused edit (index -1: no stop selected) writes nothing.
        store.set_panel(GRADIENT_PANEL, "selected_stop_index", json!(-1));
        store.set("gradient_stop_opacity", json!(10));
        host.global_written("gradient_stop_opacity", &mut store, Some(&mut model));
        let g2 = model.document().layers[0].children().unwrap()[0].fill_gradient().cloned().unwrap();
        assert_eq!(g2, g, "a refused stop edit changes nothing");
    }

    /// The engine host's active-colour arm, called directly: a write of
    /// `fill_color` sets the default and recolours the selection, inside the
    /// batch's transaction, as `stroke_cap` does above.
    #[test]
    fn the_engine_host_applies_the_active_colour() {
        use crate::geometry::element::Color;
        let mut host = EngineHost::default();
        let mut model = misaligned(&[0]);
        let mut store = StateStore::new();
        store.set("fill_color", json!("#ff0000"));
        host.global_written("fill_color", &mut store, Some(&mut model));
        assert!(model.in_txn(), "the apply opened the batch's transaction");
        model.commit_txn();
        let fills: Vec<_> = model.document().layers[0].children().unwrap().iter()
            .map(|e| e.fill().map(|f| f.color)).collect();
        let red = Color::from_hex("#ff0000");
        assert_eq!(fills, vec![red, Some(Color::BLACK)], "only the selected rect is recoloured");
        assert_eq!(model.default_fill.map(|f| f.color), red);
    }

    /// The runner reads `panel.*` from the store LIVE, so a `set_panel_state`
    /// early in the batch is seen by a condition later in it; and the context
    /// carries `active_document`. A context holding the scope's `panel` would
    /// have shadowed the write, and the mark would never run.
    #[test]
    fn a_batch_reads_its_own_panel_writes_and_the_document_facts() {
        let mut model = misaligned(&[0, 1]);
        let mut store = StateStore::new();
        store.init_panel("zz_panel", Default::default());
        let mut host = MarkHost { engine: EngineHost::default(), marks: 0 };
        let r = run_synthetic("reads_live", "click", &mut model, &mut store, &mut host);
        assert_eq!(r, Ok(Ran { doc_changed: false, state_changed: true }));
        assert_eq!(host.marks, 2, "once in the pre-flight and once for real");
        assert_eq!(store.get_panel("zz_panel", "x"), &json!(1));
        // The control: with one element selected the condition is false.
        let mut one = misaligned(&[0]);
        let mut store = StateStore::new();
        store.init_panel("zz_panel", Default::default());
        host.marks = 0;
        let r = run_synthetic("reads_live", "click", &mut one, &mut store, &mut host);
        assert_eq!(r, Ok(Ran { doc_changed: false, state_changed: true }));
        assert_eq!(host.marks, 0);
    }

    /// Only the behaviors for THIS event run. A widget with a click behavior
    /// and no double-click behavior refuses a double click, by name.
    #[test]
    fn only_the_named_events_behaviors_run() {
        let mut model = misaligned(&[0, 1]);
        let mut store = StateStore::new();
        let mut host = MarkHost { engine: EngineHost::default(), marks: 0 };
        let r = run_synthetic("clicks_only", "double_click", &mut model, &mut store, &mut host);
        assert_eq!(r, Err(Refusal::new("EmptyBehavior", "clicks_only")));
        assert_eq!(host.marks, 0);
        let r = run_synthetic("clicks_only", "click", &mut model, &mut store, &mut host);
        assert_eq!(r, Ok(Ran { doc_changed: false, state_changed: false }));
        assert_eq!(host.marks, 2);
    }

    /// A behavior's `action` runs with its `params`, and a bare identifier
    /// among them is its own name. No real panel reaches this path by id
    /// today (the one that does sits under a `foreach`), so it is driven here.
    #[test]
    fn a_behavior_action_runs_with_its_params() {
        let mut model = misaligned(&[0, 1]);
        let mut store = StateStore::new();
        store.init_panel("zz_panel", Default::default());
        let mut host = MarkHost { engine: EngineHost::default(), marks: 0 };
        let r = run_synthetic("acts_with_params", "click", &mut model, &mut store, &mut host);
        assert_eq!(r, Ok(Ran { doc_changed: false, state_changed: true }));
        assert_eq!(store.get_panel("zz_panel", "got"), &json!("artboard"));
    }

    /// A declared behavior with no body (`layers.yaml`'s tree drag, whose work
    /// is native) is refused by name. The runner never sees it.
    #[test]
    fn a_behavior_with_no_body_is_refused_by_name() {
        let mut model = misaligned(&[0, 1]);
        let ev = parse_event(&json!({"widget": "lp_tree", "event": "drag_move"})).unwrap();
        let r = run("layers_panel_content", &ev, &mut model,
                    &mut EngineHost::default());
        assert_eq!(r, Err(Refusal::new("EmptyBehavior", "lp_tree")));
    }

    /// D3: the pre-flight runs a batch on CLONES of the model and the store,
    /// and that is sound only while no panel behavior reaches an effect whose
    /// state lives outside both. The runner's only such arms write the
    /// thread-local point and anchor buffers (`buffer.*`, `anchor.*`).
    #[test]
    fn no_panel_behavior_reaches_an_effect_that_writes_outside_the_model_and_store() {
        let ws = Workspace::load().expect("workspace loads");
        let actions = ws.actions();
        let mut found: Vec<String> = vec![];
        let mut walked = 0usize;
        fn effect_keys(v: &Value, actions: &Value, seen: &mut Vec<String>, out: &mut Vec<String>,
                       walked: &mut usize) {
            match v {
                Value::Array(items) => {
                    for i in items {
                        effect_keys(i, actions, seen, out, walked);
                    }
                }
                Value::Object(m) => {
                    for (k, arg) in m {
                        *walked += 1;
                        if k.starts_with("buffer.") || k.starts_with("anchor.") {
                            out.push(k.clone());
                        }
                        if k == "dispatch" {
                            let name = arg.as_str()
                                .or_else(|| arg.get("action").and_then(Value::as_str))
                                .unwrap_or("");
                            if !seen.iter().any(|s| s == name) {
                                seen.push(name.to_string());
                                if let Some(body) = actions.get(name).and_then(|a| a.get("effects")) {
                                    effect_keys(body, actions, seen, out, walked);
                                }
                            }
                        }
                        effect_keys(arg, actions, seen, out, walked);
                    }
                }
                _ => {}
            }
        }
        fn behaviors(n: &Value, out: &mut Vec<Value>) {
            match n {
                Value::Object(m) => {
                    if let Some(Value::Array(bs)) = m.get("behavior") {
                        out.extend(bs.iter().cloned());
                    }
                    m.values().for_each(|c| behaviors(c, out));
                }
                Value::Array(a) => a.iter().for_each(|c| behaviors(c, out)),
                _ => {}
            }
        }
        let panels = ws.data()["panels"].as_object().expect("panels");
        let mut bs = vec![];
        for p in panels.values() {
            behaviors(p, &mut bs);
        }
        let mut seen = vec![];
        for b in &bs {
            if let Some(action) = b.get("action").and_then(Value::as_str) {
                effect_keys(&json!({"dispatch": action}), actions, &mut seen, &mut found,
                            &mut walked);
            }
            if let Some(effects) = b.get("effects") {
                effect_keys(effects, actions, &mut seen, &mut found, &mut walked);
            }
        }
        // Anti-vacuity: the census W2-0 ran walked 177 behaviors; 176 since
        // the Layers filter's `select_all_types` behavior was removed (no
        // port raised it; its "All" item runs its own action, WIDGET_EVENTS.md
        // "Picking a dropdown item"). A floor is a minimum, lowered only by a
        // removal that is named.
        assert!(bs.len() >= 176, "the walk found only {} behaviors", bs.len());
        assert!(walked > bs.len(), "the walk read no effect keys ({walked})");
        assert!(seen.len() > 10, "the walk followed only {} dispatches", seen.len());
        assert_eq!(found, Vec::<String>::new(),
                   "a panel behavior reaches a thread-local effect; the dry run is unsound");
    }

    // ── The value door (W2b-1b, WIDGET_EVENTS.md), on hand-built widgets ──
    // The corpus drives shipped widgets through the FFI; these pin the
    // clauses no shipped widget exercises.

    const PROBE: &str = "probe_panel_content";

    /// Run `event` on `node`, alone in a probe panel whose scope is `panel`.
    fn door(node: Value, event: Value, panel: Value) -> (Result<Ran, Refusal>, StateStore) {
        door_in(json!({}), node, event, panel)
    }

    /// `door` in a panel whose `init:` is `init`.
    fn door_in(init: Value, node: Value, event: Value, panel: Value)
               -> (Result<Ran, Refusal>, StateStore) {
        let spec = json!({"init": init,
                          "content": {"type": "container", "children": [node]}});
        let mut store = StateStore::new();
        let scope_map = panel.as_object().unwrap().iter()
            .map(|(k, v)| (k.clone(), v.clone())).collect();
        store.init_panel(PROBE, scope_map);
        let ev = parse_event(&event).expect("event parses");
        let scope = json!({"state": {}, "panel": panel, "active_document": {}});
        let mut model = Model::default();
        let r = run_widget_behavior(PROBE, &spec, &ev, &scope, &mut store, &mut model,
                                    &json!({}), &json!({}),
                                    &mut EngineHost::default());
        (r, store)
    }

    #[test]
    fn change_is_a_commit_and_its_behavior_reads_the_new_value() {
        let node = json!({"type": "number_input", "id": "w", "bind": {"value": "panel.n"},
            "behavior": [{"event": "change", "effects": [
                {"set_panel_state": {"key": "seen", "value": "panel.n"}}]}]});
        let (r, store) = door(node, json!({"widget": "w", "event": "change", "value": "7"}),
                              json!({"n": 1, "seen": null}));
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(store.get_panel(PROBE, "n").as_f64(), Some(7.0));
        assert_eq!(store.get_panel(PROBE, "seen").as_f64(), Some(7.0));
    }

    #[test]
    fn a_condition_is_read_after_the_bind_write() {
        let node = json!({"type": "number_input", "id": "w", "bind": {"value": "panel.n"},
            "behavior": [{"event": "commit", "condition": "panel.n > 10", "effects": [
                {"set_panel_state": {"key": "big", "value": "true"}}]}]});
        let ev = |t: &str| json!({"widget": "w", "event": "commit", "value": t});
        let (_, store) = door(node.clone(), ev("50"), json!({"n": 1, "big": false}));
        assert_eq!(store.get_panel(PROBE, "big"), &json!(true));
        let (r, store) = door(node, ev("5"), json!({"n": 1, "big": false}));
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(store.get_panel(PROBE, "big"), &json!(false));
    }

    #[test]
    fn a_value_that_is_not_text_is_refused_and_moves_nothing() {
        let node = json!({"type": "number_input", "id": "w", "bind": {"value": "panel.n"}});
        for value in [json!(40), json!(true), json!(["40"])] {
            let (r, store) = door(node.clone(),
                                  json!({"widget": "w", "event": "commit", "value": value}),
                                  json!({"n": 1}));
            assert_eq!(r, Err(Refusal::new("BadValue", "w")), "{value}");
            assert_eq!(store.get_panel(PROBE, "n"), &json!(1));
        }
        let (r, _) = door(node, json!({"widget": "w", "event": "commit"}), json!({"n": 1}));
        assert_eq!(r, Err(Refusal::new("MissingValue", "w")));
    }

    #[test]
    fn an_undeclared_boolean_writes_its_negation() {
        for (kind, key) in [("toggle", "checked"), ("checkbox", "value")] {
            let node = json!({"type": kind, "id": "b", "bind": {key: "panel.on"}});
            let (r, store) = door(node, json!({"widget": "b"}), json!({"on": true}));
            assert!(r.is_ok_and(|ran| ran.state_changed), "{kind}");
            assert_eq!(store.get_panel(PROBE, "on"), &json!(false), "{kind}");
        }
    }

    #[test]
    fn a_declared_press_sees_the_new_boolean_and_the_field_is_not_written() {
        let node = json!({"type": "checkbox", "id": "b", "bind": {"checked": "panel.on"},
            "behavior": [{"event": "click", "effects": [
                {"set_panel_state": {"key": "seen", "value": "event.value"}}]}]});
        let (r, store) = door(node, json!({"widget": "b", "event": "change"}),
                              json!({"on": true, "seen": null}));
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(store.get_panel(PROBE, "seen"), &json!(false));
        assert_eq!(store.get_panel(PROBE, "on"), &json!(true));
    }

    #[test]
    fn a_press_whose_only_behavior_is_skipped_writes_nothing() {
        let node = json!({"type": "toggle", "id": "b", "bind": {"checked": "panel.on"},
            "behavior": [{"event": "click", "condition": "panel.armed", "effects": [
                {"set_panel_state": {"key": "on", "value": "false"}}]}]});
        let (r, store) = door(node, json!({"widget": "b"}), json!({"on": true, "armed": false}));
        assert_eq!(r, Ok(Ran { doc_changed: false, state_changed: false }));
        assert_eq!(store.get_panel(PROBE, "on"), &json!(true));
    }

    /// The value-kind half of row 138: a press whose click entries are one
    /// body-less and one with a body runs the bodied one (it refused the
    /// whole press before), and a press whose only entry is body-less owns
    /// the press, writes no bind, and is `EmptyBehavior`.
    #[test]
    fn a_bodyless_press_entry_is_skipped_and_still_owns_the_press() {
        let node = |behavior: Value| json!({"type": "toggle", "id": "b",
            "bind": {"checked": "panel.on"}, "behavior": behavior});
        let (r, store) = door(node(json!([
            {"event": "click", "description": "native"},
            {"event": "click", "effects": [{"set_panel_state": {"key": "hit", "value": "true"}}]}])),
            json!({"widget": "b"}), json!({"on": false, "hit": false}));
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(store.get_panel(PROBE, "hit"), &json!(true));
        let (r, store) = door(node(json!([{"event": "click", "description": "native"}])),
                              json!({"widget": "b"}), json!({"on": false}));
        assert_eq!(r, Err(Refusal::new("EmptyBehavior", "b")));
        assert_eq!(store.get_panel(PROBE, "on"), &json!(false), "no bind write behind it");
    }

    /// A commit that carries an arrow key writes the field's text one step on.
    #[test]
    fn an_arrow_key_commits_the_next_step() {
        let node = json!({"type": "number_input", "id": "w", "step": 5, "max": 20, "bind": {"value": "panel.n"}});
        let (r, store) = door(node, json!({"widget": "w", "event": "commit", "value": "12", "key": "ArrowUp"}), json!({"n": 1}));
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(store.get_panel(PROBE, "n"), &json!(15), "the text, not the value that was shown, goes on");
    }

    #[test]
    fn an_inert_value_widget_is_refused_as_empty() {
        let (r, _) = door(json!({"type": "number_input", "id": "w"}),
                          json!({"widget": "w", "event": "commit", "value": "5"}), json!({}));
        assert_eq!(r, Err(Refusal::new("EmptyBehavior", "w")));
        let (r, _) = door(json!({"type": "toggle", "id": "b", "bind": {"checked": "state.x"}}),
                          json!({"widget": "b"}), json!({}));
        assert_eq!(r, Err(Refusal::new("EmptyBehavior", "b")));
    }

    #[test]
    fn the_two_way_bind_writes_the_mapped_global_before_the_behaviors() {
        let init = json!({"n": "state.gn", "b": "state.gb", "e": "state.a + 1"});
        let node = json!({"type": "number_input", "id": "w", "bind": {"value": "panel.n"},
            "behavior": [{"event": "commit", "effects": [
                {"set_panel_state": {"key": "seen", "value": "state.gn"}}]}]});
        let (r, store) = door_in(init.clone(), node,
                                 json!({"widget": "w", "event": "commit", "value": "7"}),
                                 json!({"n": 1, "seen": null}));
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(store.get("gn").as_f64(), Some(7.0));
        assert_eq!(store.get_panel(PROBE, "seen").as_f64(), Some(7.0));
        // An expression mapping is not a two-way bind.
        let node = json!({"type": "number_input", "id": "w", "bind": {"value": "panel.e"}});
        let (_, store) = door_in(init.clone(), node,
                                 json!({"widget": "w", "event": "commit", "value": "7"}),
                                 json!({"e": 1}));
        assert_eq!(store.get("a"), &Value::Null);
        assert_eq!(store.get_panel(PROBE, "e").as_f64(), Some(7.0));
        // An undeclared press writes both; a declared one writes neither.
        let node = json!({"type": "toggle", "id": "t", "bind": {"checked": "panel.b"}});
        let (_, store) = door_in(init.clone(), node, json!({"widget": "t"}), json!({"b": true}));
        assert_eq!((store.get_panel(PROBE, "b"), store.get("gb")), (&json!(false), &json!(false)));
        let node = json!({"type": "toggle", "id": "t", "bind": {"checked": "panel.b"},
            "behavior": [{"event": "click", "effects": [
                {"set_panel_state": {"key": "x", "value": "1"}}]}]});
        let (_, store) = door_in(init, node, json!({"widget": "t"}), json!({"b": true}));
        assert_eq!((store.get_panel(PROBE, "b"), store.get("gb")), (&json!(true), &Value::Null));
    }

    #[test]
    fn text_entry_events_are_not_commits() {
        let node = json!({"type": "text_input", "id": "t", "bind": {"value": "panel.q"},
            "behavior": [{"event": "input", "effects": [
                {"set_panel_state": {"key": "typed", "value": "true"}}]}]});
        // `input` runs its own behavior and writes no bind; it carries the
        // field's text (WIDGET_EVENTS.md, "Typing in a text field"), and
        // without it the event is refused (until 2026-10-27 it ran textless).
        let (r, store) = door(node.clone(), json!({"widget": "t", "event": "input", "value": "a"}),
                              json!({"q": "", "typed": false}));
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(store.get_panel(PROBE, "typed"), &json!(true));
        assert_eq!(store.get_panel(PROBE, "q"), &json!(""), "no bind write");
        let (r, _) = door(node.clone(), json!({"widget": "t", "event": "input"}),
                          json!({"q": "", "typed": false}));
        assert_eq!(r.err().map(|e| e.class), Some("MissingValue"));
        // A commit writes the bind and does not run the `input` behavior.
        let (r, store) = door(node, json!({"widget": "t", "event": "commit", "value": "abc"}),
                              json!({"q": "", "typed": false}));
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(store.get_panel(PROBE, "q"), &json!("abc"));
        assert_eq!(store.get_panel(PROBE, "typed"), &json!(false));
    }

    /// FINDING 13, STEP 2b (WIDGET_EVENTS.md §The bound target): a commit on
    /// the Color Picker's strip or field writes the PICK, rounded half away
    /// from zero, to the widget's own binds. Replays every vector of step 1's
    /// corpus: the strip's hue vectors against `bind.value`, the field's
    /// against `bind.saturation` and `bind.brightness`.
    #[test]
    fn a_picker_commit_writes_the_corpus_written_pick_to_its_binds() {
        let text = std::fs::read_to_string("../test_fixtures/algorithms/picker_picks.json").unwrap();
        let doc: Value = serde_json::from_str(&text).unwrap();
        let strip = json!({"type": "color_hue_bar", "bind": {"value": "dialog.h"}});
        let field = json!({"type": "color_gradient",
                           "bind": {"hue": "dialog.h", "saturation": "dialog.s", "brightness": "dialog.b"}});
        let (mut strips, mut fields) = (0, 0);
        for vec in doc["vectors"].as_array().unwrap() {
            if vec["function"] == "strip_value" && vec["max"] == json!(359.0) {
                let v = vec["v"].as_f64().unwrap().clamp(0.0, 1.0);
                assert_eq!(picker_pick_writes(&strip, &json!(v), "h"),
                           vec![("dialog.h".to_string(), vec["written"].as_f64().unwrap())], "{}", vec["name"]);
                strips += 1;
            } else if vec["function"] == "gradient_sb" {
                let (u, v) = (vec["u"].as_f64().unwrap().clamp(0.0, 1.0), vec["v"].as_f64().unwrap().clamp(0.0, 1.0));
                assert_eq!(picker_pick_writes(&field, &json!([u, v]), "h"),
                           vec![("dialog.s".to_string(), vec["written"][0].as_f64().unwrap()),
                                ("dialog.b".to_string(), vec["written"][1].as_f64().unwrap())], "{}", vec["name"]);
                fields += 1;
            }
        }
        assert!(strips >= 6 && fields >= 11, "the corpus reached the arm ({strips}, {fields})");
    }

    /// `picker_commits.json`'s writes, exactly: each written vector's bind
    /// roles against `picker_pick_writes` on the parsed `value`.
    #[test]
    fn a_picker_commit_writes_replay_picker_commits_json() {
        let text = std::fs::read_to_string("../test_fixtures/algorithms/picker_commits.json").unwrap();
        let doc: Value = serde_json::from_str(&text).unwrap();
        let strip = json!({"type": "color_hue_bar", "bind": {"value": "dialog.h"}});
        let field = json!({"type": "color_gradient",
                           "bind": {"hue": "dialog.h", "saturation": "dialog.s", "brightness": "dialog.b"}});
        let mut seen = 0;
        for vec in doc["vectors"].as_array().unwrap() {
            let Some(writes) = vec.get("writes") else { continue };
            let channel = vec["radio_channel"].as_str().unwrap_or("h");
            let strips = format!("dialog.{channel}");
            let (node, roles): (&Value, Vec<(&str, &str)>) = if vec["kind"] == "color_hue_bar" {
                (&strip, vec![("value", &strips)])
            } else {
                (&field, vec![("saturation", "dialog.s"), ("brightness", "dialog.b")])
            };
            let want: Vec<(String, f64)> = roles.iter()
                .map(|(role, target)| (target.to_string(), writes[*role].as_f64().unwrap())).collect();
            assert_eq!(picker_pick_writes(node, &vec["value"], channel), want, "{}", vec["name"]);
            seen += 1;
        }
        assert!(seen >= 14, "the fixture's written vectors reached the arm ({seen})");
    }
}

/// THE BARE-VERB LAW on the ENGINE's route (STATUS-jas row 378): every bare
/// verb the schema declares does what its one-key form does, through the same
/// `run_batch` (pre-flight, then the real run) and production [`EngineHost`]
/// every engine door uses. The cases are `test_fixtures/bare_verbs/bare_verbs.json`
/// (`interpreter::bare_verb_corpus`), the verbs the schema's.
#[cfg(test)]
mod bare_verb_law_tests {
    use super::*;
    use crate::interpreter::bare_verb_corpus as corpus;
    use serde_json::json;

    const PORT: &str = "engine";

    /// Everything a bare verb can touch on the engine: the document (its
    /// selection included), the journal, the dialog and its preview snapshot,
    /// the store's state, every request the host names for the shell, and the
    /// run's own verdict (a refusal names what it refused).
    fn fingerprint(store: &StateStore, model: &Model, host: &EngineHost,
                   ran: &Result<Ran, Refusal>) -> Value {
        json!({
            "document": corpus::document_json(model.document()),
            "journal_head": model.journal_head(),
            "can_undo": model.can_undo(),
            "is_modified": model.is_modified(),
            "in_txn": model.in_txn(),
            "dialog_id": store.dialog_id(),
            "dialog_snapshot": store.has_dialog_snapshot(),
            "state": store.eval_context(),
            "closed_window": host.closed_window,
            "save_all_then_close": host.save_all_then_close,
            "clipboard_write": host.clipboard_write,
            "export_pdf": host.export_pdf,
            "removed_tab": host.removed_tab,
            "timers": host.timers.len(),
            "ran": format!("{ran:?}"),
        })
    }

    /// (nothing, one-key, bare) for one case: three fresh engines on ONE
    /// decode of the setup file, the setup run as its own batch, then the
    /// subject batch.
    fn outcomes(case: &Value) -> [Value; 3] {
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        let actions = ws.actions().clone();
        let dialogs = ws.data()["dialogs"].clone();
        let doc = crate::geometry::svg::open_svg_document(&corpus::svg(case["setup_svg"].as_str().unwrap()));
        let saved = case.get("host_saved_svg").and_then(Value::as_str).map(corpus::svg);
        corpus::subjects(case).map(|subject| {
            let mut store = StateStore::new();
            let mut model = Model::new(doc.clone(), None);
            let setup = corpus::setup(case);
            if !setup.is_empty() {
                let mut host = EngineHost::default().with_saved_svg(saved.clone());
                let r = run_batch(None, &setup, json!({}), &json!({}), &mut store, &mut model,
                                  &actions, &dialogs, &mut host);
                assert!(r.is_ok(), "{}: the setup ran on the engine: {r:?}", case["verb"]);
            }
            let mut host = EngineHost::default().with_saved_svg(saved.clone());
            let ran = run_batch(None, &subject, json!({}), &json!({}), &mut store, &mut model,
                                &actions, &dialogs, &mut host);
            fingerprint(&store, &model, &host, &ran)
        })
    }

    #[test]
    fn a_bare_verb_does_what_its_one_key_form_does_on_the_engine() {
        corpus::assert_all(PORT, &corpus::checked_cases(), outcomes);
    }
}

/// THE SHIPPED-VERB CENSUS on the ENGINE's route (STATUS-jas row 385): the
/// engine names an effect it does not run (`run_batch` refuses the batch,
/// `UnknownEffect` / `UnknownDocEffect`, the reference's `unknown_effect`),
/// and every shipped verb, `test_fixtures/unknown_effect/shipped_verbs.json`,
/// is driven through the same `run_batch` and production [`EngineHost`] the
/// action door builds (the engine's layout lent, as `jas_layout_load` seeds
/// it). The set it names unknown must equal the fixture's `engine` row, both
/// ways. The reference, the web and Swift read the same file (row 381).
#[cfg(test)]
mod unknown_effect_census_tests {
    use super::*;
    use serde_json::json;

    const PORT: &str = "engine";

    /// `test_fixtures/<rel>`, parsed. The corpus-completeness gate reads a
    /// `read_fixture("<family>/<file>")` call as this runner's claim on the file.
    fn read_fixture(rel: &str) -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test_fixtures").join(rel);
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()))
    }

    /// The keys one batch is refused as unknown for, on a fresh engine holding
    /// an empty document and the shipped Default layout (1200 x 900 panes, the
    /// engine's nominal viewport).
    fn unknown(effects: &[Value]) -> Vec<String> {
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace");
        let mut layout = crate::layout_seed::from_default_layout(ws.data(), "Default").expect("the Default layout");
        layout.ensure_pane_layout(1200.0, 900.0);
        let mut host = EngineHost::with_layout(Some(layout));
        let mut store = StateStore::new();
        let mut model = Model::default();
        let ran = run_batch(None, effects, json!({}), &json!({}), &mut store, &mut model,
                            ws.actions(), &ws.data()["dialogs"], &mut host);
        match ran {
            Err(r) if r.class == "PlatformEffect" => r.detail.strip_prefix("UnknownEffect:")
                .or_else(|| r.detail.strip_prefix("UnknownDocEffect:"))
                .map(|k| vec![k.to_string()]).unwrap_or_default(),
            _ => vec![],
        }
    }

    #[test]
    fn an_effect_the_engine_does_not_run_is_named() {
        assert_eq!(unknown(&[json!({"planted_verb": null})]), vec!["planted_verb"]);
        assert_eq!(unknown(&[json!({"doc.planted_verb": null})]), vec!["doc.planted_verb"]);
    }

    #[test]
    fn an_effect_the_engine_runs_is_not_named() {
        // CONTROLS: a runner arm, a host claim (row 378's clipboard), and the
        // lent layout's `layout:` (refused unknown with no layout lent). Every
        // `layout` field but `op` is an expression, so the pane is quoted.
        assert_eq!(unknown(&[json!({"set": {"a_planted_key": "1"}})]), Vec::<String>::new());
        assert_eq!(unknown(&[json!({"doc.copy_selection_to_clipboard": null})]), Vec::<String>::new());
        assert_eq!(unknown(&[json!({"layout": {"op": "toggle_pane", "kind": "'toolbar'"}})]), Vec::<String>::new());
    }

    /// The census found the engine had no `release_transform` (Object >
    /// Transform > Release Transform, the Scale dialog's wrapper undone): the
    /// web ran `Controller::release_transform` and the engine refused the verb
    /// `UnknownEffect`, row 205's class (Make / Release Compound Shape). The
    /// engine now runs the same law: the selected wrapper is released in place.
    #[test]
    fn the_engine_releases_a_selected_transform_as_the_controller_law_does() {
        use crate::geometry::live::{LiveVariant, TransformedElem};
        use crate::geometry::element::{CommonProps, Element, LayerElem, RectElem, Transform};
        use crate::document::document::{Document, ElementSelection};
        let rect = Element::Rect(RectElem {
            x: 2.0, y: 2.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0, fill: None, stroke: None,
            common: CommonProps { id: Some("child".into()), ..CommonProps::default() },
            fill_gradient: None, stroke_gradient: None,
        });
        let w = TransformedElem::new(std::rc::Rc::new(rect), Transform::scale(2.0, 3.0), false);
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(Element::Live(LiveVariant::Transformed(w)))],
            isolated_blending: false, knockout_group: false, common: CommonProps::default(), color: None, prints: true,
        });
        let mut doc = Document { layers: vec![layer], ..Document::default() };
        doc.selection = vec![ElementSelection::all(vec![0, 0])];
        let mut law = Model::new(doc.clone(), None);
        crate::document::controller::Controller::release_transform(&mut law);
        assert_ne!(law.document().layers, doc.layers, "CONTROL: the law releases this wrapper");

        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace");
        let mut model = Model::new(doc, None);
        let mut store = StateStore::new();
        let mut host = EngineHost::default();
        let ran = run_batch(None, &[json!("snapshot"), json!({"release_transform": true})], json!({}), &json!({}),
                            &mut store, &mut model, ws.actions(), &ws.data()["dialogs"], &mut host);
        assert!(ran.is_ok(), "the engine runs release_transform: {ran:?}");
        assert_eq!(model.document().layers, law.document().layers, "the engine's release is the law's");
    }

    #[test]
    fn every_shipped_verb_the_engine_does_not_run_is_declared_and_no_declaration_is_stale() {
        let fx = read_fixture("unknown_effect/shipped_verbs.json");
        let verbs = fx["verbs"].as_object().expect("verbs");
        assert!(verbs.len() >= 120, "CONTROL: the population is the shipped one: {}", verbs.len());
        let declared: std::collections::BTreeSet<String> = fx["not_run"][PORT].as_object()
            .unwrap_or_else(|| panic!("the fixture has an {PORT} row"))
            .keys().cloned().collect();
        let mut unrun = std::collections::BTreeSet::new();
        // A verb whose run panics is named, never read as run or not run.
        let mut panicked = Vec::new();
        for (verb, arg) in verbs {
            let mut one = Map::new();
            one.insert(verb.clone(), arg.clone());
            let batch = [Value::Object(one)];
            match std::panic::catch_unwind(|| unknown(&batch)) {
                Ok(named) if named.contains(verb) => { unrun.insert(verb.clone()); }
                Ok(_) => {}
                Err(_) => panicked.push(verb.clone()),
            }
        }
        assert!(panicked.is_empty(), "the census cannot read these verbs (each panicked): {panicked:?}");
        let silent: Vec<&String> = unrun.difference(&declared).collect();
        let stale: Vec<&String> = declared.difference(&unrun).collect();
        assert!(silent.is_empty(), "shipped verbs the engine does not run, undeclared: {silent:?}");
        assert!(stale.is_empty(), "declared not-run, but the engine runs them now: drop the rows: {stale:?}");
    }
}
