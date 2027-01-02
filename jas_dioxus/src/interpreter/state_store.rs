//! Reactive state store — Rust port of workspace_interpreter/state_store.py.
//!
//! Manages global state, panel-scoped state, and change notifications.
//! Uses callbacks (closures) for reactivity — the Dioxus layer connects
//! these to signal updates.

use std::collections::HashMap;
use serde_json;

/// Reactive state store for global, panel-scoped, tool-scoped, and
/// dialog-scoped state. Mirrors `jas_flask/static/js/engine/store.mjs`
/// except for reactivity (handled by Dioxus signals at the UI layer).
///
/// `Clone` so a caller can run a batch on a copy first (the Windows engine's
/// pre-flight, FB wave 2 A6). Every field is a plain value.
/// One parent dialog's frame, kept under a nested dialog (`push_dialog`).
#[derive(Debug, Clone, PartialEq)]
struct DialogFrame {
    id: Option<String>,
    state: Option<HashMap<String, serde_json::Value>>,
    params: Option<HashMap<String, serde_json::Value>>,
    on_change: Option<String>,
    dirty: bool,
    snapshot: Option<HashMap<String, serde_json::Value>>,
    result_to: Option<String>,
    props: HashMap<String, serde_json::Value>,
}

#[derive(Clone)]
pub struct StateStore {
    state: HashMap<String, serde_json::Value>,
    panels: HashMap<String, HashMap<String, serde_json::Value>>,
    active_panel: Option<String>,
    /// Per-tool local state. YAML handlers read/write via `$tool.<id>.<key>`
    /// paths; the `set` effect routes prefixed targets here via
    /// [`StateStore::set_tool`].
    tools: HashMap<String, HashMap<String, serde_json::Value>>,
    dialog: Option<HashMap<String, serde_json::Value>>,
    dialog_id: Option<String>,
    dialog_params: Option<HashMap<String, serde_json::Value>>,
    /// The open dialog's derived properties, `{key: {"get": expr, "set":
    /// expr}}` from its `state:` section. A `get` is computed on read from
    /// the sibling state (`eval_context`); a `set` runs its lambda on write
    /// (`set_dialog`). The reference's `_dialog_props`.
    dialog_props: HashMap<String, serde_json::Value>,
    /// Captured original values of state keys named in the open dialog's
    /// `preview_targets`. Restored on close_dialog unless first cleared
    /// by the `clear_dialog_snapshot` effect (used by OK actions).
    dialog_snapshot: Option<HashMap<String, serde_json::Value>>,
    /// Action name fired by the post-run hook in `run_effects` when
    /// the dialog mutates. Set by `open_dialog` from the dialog
    /// spec's `on_change` field. Cleared on `close_dialog`.
    dialog_on_change: Option<String>,
    /// Set by every `set_dialog` write; consumed by the post-run hook
    /// to decide whether to fire the dialog's `on_change` action.
    dialog_dirty: bool,
    /// Re-entrancy guard: true while the post-run hook is dispatching
    /// the on_change action. Prevents the action's own `set` effects
    /// (or any nested run_effects calls) from re-triggering the hook.
    dialog_firing_on_change: bool,
    /// A nested dialog (the Color Picker from Layer Options) is PUSHED over
    /// its parent: each entry is a parent's whole dialog frame, restored by
    /// `close_dialog`. `dialog_result_to` is the open dialog's own: the parent
    /// field its result lands in when it closes with one
    /// (`close_dialog: {result: ...}`). The reference's `push_dialog`.
    dialog_stack: Vec<DialogFrame>,
    dialog_result_to: Option<String>,
    /// Workspace-loaded reference data (swatch_libraries,
    /// brush_libraries, etc.). Mirrors the JS-side `data` namespace
    /// from jas_flask/static/js/engine/store.mjs. Mutated by the
    /// data.* and brush.* effect handlers.
    data: serde_json::Value,
    /// Pending writes from canvas-tool effects to the workspace's
    /// AppState (panel-state fields). Effect handlers can't reach
    /// AppState directly, so they push (panel_id, key, value) tuples
    /// here and the canvas event-routing code in workspace/app.rs
    /// drains and applies them after each tool dispatch via
    /// `apply_artboards_panel_field` (or panel-equivalent).
    /// Used by the Artboard tool's doc.artboard.probe_hit to update
    /// the artboards panel-selection on canvas click. See
    /// ARTBOARD_TOOL.md §Selection coupling.
    pending_panel_state_writes: Vec<(String, String, serde_json::Value)>,
    /// File writes an effect asked for, in order, for the HOST to drain
    /// (`brush.save_library`, the brush-library design B.2): the interpreter
    /// does no file I/O. Each is `{kind, slug, manifest}`. Mirrors the
    /// reference's `StateStore.pending_writes` and Swift's `pendingWrites`.
    pub pending_writes: Vec<serde_json::Value>,
    /// The menu an effect asked the HOST to pop up (`open_menu`), by its
    /// declared menu item id; the latest request wins. Mirrors the
    /// reference's `StateStore.pending_menu` and Swift's `pendingMenu`.
    pub pending_menu: Option<String>,
    /// The writes a hosted effects batch reports to its host, in write
    /// order, or `None` when no batch is recording (FB wave 2b, A11 and
    /// W2b-5). Only a hosted batch opens it, so a store that is never run
    /// hosted records nothing.
    writes: Option<Vec<StoreWrite>>,
}

/// One store write a hosted effects batch reports (FB wave 2b). The
/// reference fires its store subscriptions from the same writes:
/// `StateStore.set` for a global, and `set_panel` / `list_push` for a panel
/// key (`workspace_interpreter/state_store.py`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreWrite {
    /// A global `state.*` key.
    Global(String),
    /// A key in a panel's own scope: the panel's CONTENT id
    /// (`panel_content_id`), then the key.
    Panel(String, String),
}

/// The panel CONTENT id a `panel:` reference names: the short kind gains the
/// `_panel_content` suffix, and an id that already carries it passes through.
/// The reference's `state_store.panel_content_id` and Swift's
/// `StateStore.panelContentId`, one rule in three ports.
pub fn panel_content_id(raw: &str) -> String {
    if raw.ends_with("_panel_content") {
        raw.to_string()
    } else {
        format!("{raw}_panel_content")
    }
}

impl StateStore {
    pub fn new() -> Self {
        StateStore {
            state: HashMap::new(),
            panels: HashMap::new(),
            active_panel: None,
            tools: HashMap::new(),
            dialog: None,
            dialog_id: None,
            dialog_params: None,
            dialog_props: HashMap::new(),
            dialog_snapshot: None,
            dialog_on_change: None,
            dialog_dirty: false,
            dialog_firing_on_change: false,
            dialog_stack: Vec::new(),
            dialog_result_to: None,
            data: serde_json::Value::Object(serde_json::Map::new()),
            pending_panel_state_writes: Vec::new(),
            pending_writes: Vec::new(),
            pending_menu: None,
            writes: None,
        }
    }

    /// Queue a panel-state write for the canvas event-routing code
    /// to apply against AppState. Used by canvas-tool effects that
    /// need to mutate panel state (e.g. the Artboard tool writing
    /// the artboards panel-selection on click-to-activate).
    pub fn push_panel_state_write(
        &mut self,
        panel_id: &str,
        key: &str,
        value: serde_json::Value,
    ) {
        self.pending_panel_state_writes.push((
            panel_id.to_string(),
            key.to_string(),
            value,
        ));
    }

    /// Drain all queued panel-state writes. Returns owned tuples;
    /// the buffer is left empty.
    pub fn drain_panel_state_writes(
        &mut self,
    ) -> Vec<(String, String, serde_json::Value)> {
        std::mem::take(&mut self.pending_panel_state_writes)
    }

    /// Initialise the data namespace from a JSON object. Replaces
    /// any existing data. App startup typically calls this with the
    /// loaded workspace so data.brush_libraries / data.swatch_libraries
    /// resolve in YAML expressions.
    pub fn set_data(&mut self, data: serde_json::Value) {
        self.data = data;
    }

    pub fn data(&self) -> &serde_json::Value {
        &self.data
    }

    /// Read a dotted path inside `data`. Path may include the
    /// `data.` prefix or omit it; both walk the same tree. Returns
    /// `Value::Null` for any missing intermediate.
    pub fn get_data_path(&self, raw_path: &str) -> serde_json::Value {
        let path = raw_path.strip_prefix("data.").unwrap_or(raw_path);
        if path.is_empty() {
            return self.data.clone();
        }
        let mut cur = &self.data;
        for seg in path.split('.') {
            match cur.get(seg) {
                Some(v) => cur = v,
                None => return serde_json::Value::Null,
            }
        }
        cur.clone()
    }

    /// Write a value at a dotted path inside `data`. Intermediate
    /// objects are created on demand. Numeric segments index into
    /// arrays when the parent is already an array.
    pub fn set_data_path(&mut self, raw_path: &str, value: serde_json::Value) {
        let path = raw_path.strip_prefix("data.").unwrap_or(raw_path);
        if path.is_empty() {
            self.data = value;
            return;
        }
        if !self.data.is_object() {
            self.data = serde_json::Value::Object(serde_json::Map::new());
        }
        let segs: Vec<&str> = path.split('.').collect();
        let Some((last, parents)) = segs.split_last() else { return };
        let mut cur = &mut self.data;
        for seg in parents {
            match cur {
                serde_json::Value::Array(arr) => {
                    let Ok(idx) = seg.parse::<usize>() else { return };
                    if idx >= arr.len() { return }
                    cur = &mut arr[idx];
                }
                serde_json::Value::Object(map) => {
                    cur = map
                        .entry(seg.to_string())
                        .or_insert_with(|| serde_json::json!({}));
                }
                _ => return,
            }
        }
        if let Some(map) = cur.as_object_mut() {
            map.insert(last.to_string(), value);
        } else if let Some(arr) = cur.as_array_mut() {
            if let Ok(idx) = last.parse::<usize>() {
                if idx < arr.len() {
                    arr[idx] = value;
                }
            }
        }
    }

    pub fn from_defaults(defaults: &serde_json::Value) -> Self {
        let mut store = Self::new();
        if let serde_json::Value::Object(map) = defaults {
            for (key, defn) in map {
                let default_val = if let serde_json::Value::Object(d) = defn {
                    d.get("default").cloned().unwrap_or(serde_json::Value::Null)
                } else {
                    defn.clone()
                };
                store.state.insert(key.clone(), default_val);
            }
        }
        store
    }

    // ── Dialog state ─────────────────────────────────────

    pub fn init_dialog(
        &mut self,
        dialog_id: &str,
        defaults: HashMap<String, serde_json::Value>,
        params: Option<HashMap<String, serde_json::Value>>,
    ) {
        self.init_dialog_with_props(dialog_id, defaults, params, HashMap::new());
    }

    /// `init_dialog` with the dialog's derived properties (`dialog_props`).
    pub fn init_dialog_with_props(
        &mut self,
        dialog_id: &str,
        defaults: HashMap<String, serde_json::Value>,
        params: Option<HashMap<String, serde_json::Value>>,
        props: HashMap<String, serde_json::Value>,
    ) {
        self.dialog_id = Some(dialog_id.to_string());
        self.dialog = Some(defaults);
        self.dialog_params = params;
        self.dialog_props = props;
    }

    /// The scope a dialog getter or setter reads: the dialog's stored values
    /// by bare name, plus `state`, `param` and `panel`: the active panel's values
    /// over the Artboards panel's, for the reference point of Artboard Options
    /// counts whichever panel is active (DIALOGS.md).
    fn dialog_local_scope(&self) -> serde_json::Map<String, serde_json::Value> {
        let mut local: serde_json::Map<String, serde_json::Value> = self.dialog.iter()
            .flatten()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        local.insert("state".to_string(), serde_json::Value::Object(
            self.state.iter().map(|(k, v)| (k.clone(), v.clone())).collect()));
        let panel = [Some(&"artboards_panel_content".to_string()), self.active_panel.as_ref()].into_iter().flatten()
            .filter_map(|pid| self.panels.get(pid))
            .flat_map(|scope| scope.iter().map(|(k, v)| (k.clone(), v.clone()))).collect();
        local.insert("panel".to_string(), serde_json::Value::Object(panel));
        if let Some(params) = &self.dialog_params {
            local.insert("param".to_string(), serde_json::Value::Object(
                params.iter().map(|(k, v)| (k.clone(), v.clone())).collect()));
        }
        local
    }

    pub fn get_dialog(&self, key: &str) -> &serde_json::Value {
        self.dialog.as_ref()
            .and_then(|d| d.get(key))
            .unwrap_or(&serde_json::Value::Null)
    }

    pub fn set_dialog(&mut self, key: &str, value: serde_json::Value) {
        if self.dialog.is_none() {
            return;
        }
        // A derived property: its `set` lambda writes the keys it assigns,
        // and one with a `get` and no `set` is read-only (the reference's
        // `set_dialog`).
        if let Some(prop) = self.dialog_props.get(key) {
            if let Some(set_expr) = prop.get("set").and_then(|v| v.as_str()) {
                let writes = self.run_dialog_setter(set_expr, &value);
                if let Some(ref mut d) = self.dialog {
                    for (target, val) in writes {
                        d.insert(target, val);
                    }
                }
                self.dialog_dirty = true;
                return;
            }
            if prop.get("get").is_some() {
                return;
            }
        }
        if let Some(ref mut d) = self.dialog {
            d.insert(key.to_string(), value);
            self.dialog_dirty = true;
        }
    }

    /// Apply a `fun v -> body` setter to `value`, returning the dialog keys
    /// its `<-` assignments write.
    fn run_dialog_setter(&self, set_expr: &str, value: &serde_json::Value) -> Vec<(String, serde_json::Value)> {
        let expr_str = set_expr.trim();
        let (Some(rest), Some(arrow)) = (expr_str.strip_prefix("fun "), expr_str.find("->")) else {
            return Vec::new();
        };
        let param = rest[..arrow - 4].trim().trim_matches(|c: char| c == '(' || c == ')').trim();
        let mut local = self.dialog_local_scope();
        local.insert(param.to_string(), value.clone());
        super::expr::eval_with_store(expr_str[arrow + 2..].trim(), &serde_json::Value::Object(local))
            .into_iter()
            .map(|(target, val)| (target, super::effects::value_to_json(&val)))
            .collect()
    }

    /// Set the dialog's on_change action name. Called by the
    /// open_dialog effect when the dialog spec declares an
    /// on_change field.
    pub fn set_dialog_on_change(&mut self, action: Option<String>) {
        self.dialog_on_change = action;
    }

    pub fn dialog_on_change(&self) -> Option<&str> {
        self.dialog_on_change.as_deref()
    }

    /// Take the dirty flag, leaving it false. Used by the post-run
    /// hook in run_effects to decide whether to fire on_change.
    pub fn take_dialog_dirty(&mut self) -> bool {
        let was = self.dialog_dirty;
        self.dialog_dirty = false;
        was
    }

    pub fn is_firing_on_change(&self) -> bool {
        self.dialog_firing_on_change
    }

    pub fn set_firing_on_change(&mut self, firing: bool) {
        self.dialog_firing_on_change = firing;
    }

    pub fn dialog_id(&self) -> Option<&str> {
        self.dialog_id.as_deref()
    }

    pub fn dialog_params(&self) -> Option<&HashMap<String, serde_json::Value>> {
        self.dialog_params.as_ref()
    }

    /// Keep the open dialog under the next one: the next `init_dialog` opens
    /// the child over it, and `close_dialog` returns to it intact. The child
    /// starts with no preview snapshot, and `result_to` names the parent's
    /// field that the child's result is written to.
    pub fn push_dialog(&mut self, result_to: Option<String>) {
        self.dialog_stack.push(DialogFrame {
            id: self.dialog_id.take(),
            state: self.dialog.take(),
            params: self.dialog_params.take(),
            on_change: self.dialog_on_change.take(),
            dirty: self.dialog_dirty,
            snapshot: self.dialog_snapshot.take(),
            result_to: self.dialog_result_to.take(),
            props: std::mem::take(&mut self.dialog_props),
        });
        self.dialog_dirty = false;
        self.dialog_result_to = result_to;
    }

    pub fn dialog_result_to(&self) -> Option<&str> {
        self.dialog_result_to.as_deref()
    }

    /// How many dialogs are open: 0, 1, or more when nested.
    pub fn dialog_depth(&self) -> usize {
        usize::from(self.dialog_id.is_some()) + self.dialog_stack.len()
    }

    pub fn close_dialog(&mut self) {
        if let Some(parent) = self.dialog_stack.pop() {
            self.dialog_id = parent.id;
            self.dialog = parent.state;
            self.dialog_params = parent.params;
            self.dialog_on_change = parent.on_change;
            self.dialog_dirty = parent.dirty;
            self.dialog_snapshot = parent.snapshot;
            self.dialog_result_to = parent.result_to;
            self.dialog_props = parent.props;
            return;
        }
        self.dialog_result_to = None;
        self.dialog_id = None;
        self.dialog = None;
        self.dialog_params = None;
        self.dialog_props.clear();
        self.dialog_on_change = None;
        self.dialog_dirty = false;
        // dialog_firing_on_change is intentionally NOT cleared here —
        // close_dialog can be invoked from inside an on_change-fired
        // chain, and the guard must remain set until run_effects
        // unwinds.
    }

    /// Capture the current value of every state key referenced by a
    /// dialog's `preview_targets`. Phase 0 supports only top-level state
    /// keys (no dots in the path); deep paths are silently skipped and
    /// will land alongside their first real consumer in Phase 8/9.
    /// `targets` maps `dialog_state_key` → `state_key`.
    pub fn capture_dialog_snapshot(&mut self, targets: &HashMap<String, String>) {
        let mut snap = HashMap::new();
        for state_key in targets.values() {
            if !state_key.contains('.') {
                snap.insert(state_key.clone(), self.get(state_key).clone());
            }
        }
        self.dialog_snapshot = Some(snap);
    }

    pub fn dialog_snapshot(&self) -> Option<&HashMap<String, serde_json::Value>> {
        self.dialog_snapshot.as_ref()
    }

    pub fn clear_dialog_snapshot(&mut self) {
        self.dialog_snapshot = None;
    }

    pub fn has_dialog_snapshot(&self) -> bool {
        self.dialog_snapshot.is_some()
    }

    // ── Global state ─────────────────────────────────────

    pub fn get(&self, key: &str) -> &serde_json::Value {
        self.state.get(key).unwrap_or(&serde_json::Value::Null)
    }

    pub fn set(&mut self, key: &str, value: serde_json::Value) {
        if let Some(journal) = self.writes.as_mut() {
            journal.push(StoreWrite::Global(key.to_string()));
        }
        self.state.insert(key.to_string(), value);
    }

    /// Write globals and report none of them: values that a write already
    /// being reported brought with it, so a report would apply it again. The
    /// reference's `adopt`.
    pub fn adopt(&mut self, values: impl IntoIterator<Item = (String, serde_json::Value)>) {
        self.state.extend(values);
    }

    /// [`Self::adopt`] for a panel's fields. Nothing for a panel with no scope.
    pub fn adopt_panel(&mut self, panel_id: &str, values: impl IntoIterator<Item = (String, serde_json::Value)>) {
        if let Some(scope) = self.panels.get_mut(&panel_content_id(panel_id)) {
            scope.extend(values);
        }
    }

    pub fn get_all(&self) -> &HashMap<String, serde_json::Value> {
        &self.state
    }

    /// Start recording writes, for a hosted effects batch to report (FB
    /// wave 2b, A11). True when this call opened the journal; false when it
    /// was already open, so only the outermost batch closes it.
    pub fn open_writes(&mut self) -> bool {
        if self.writes.is_some() {
            return false;
        }
        self.writes = Some(Vec::new());
        true
    }

    /// The writes made since the last take, in write order. Empty when the
    /// journal is closed.
    pub fn take_writes(&mut self) -> Vec<StoreWrite> {
        self.writes.as_mut().map(std::mem::take).unwrap_or_default()
    }

    /// Stop recording writes and drop anything untaken.
    pub fn close_writes(&mut self) {
        self.writes = None;
    }

    /// Journal a panel write under the panel's CONTENT id, whichever spelling
    /// the caller used, as the reference notifies its panel subscribers.
    fn journal_panel_write(&mut self, panel_id: &str, key: &str) {
        if let Some(journal) = self.writes.as_mut() {
            journal.push(StoreWrite::Panel(panel_content_id(panel_id), key.to_string()));
        }
    }

    // ── Panel state ──────────────────────────────────────
    //
    // Every method that takes a panel id takes EITHER spelling, the short
    // kind (`symbols`) or the content id (`symbols_panel_content`), and keys
    // the scope by the content id (`panel_content_id`), as the reference's
    // store and Swift's do. The YAML writes the short kind at every
    // `set_panel_state` site; the bundle seeds every scope by content id.

    pub fn init_panel(&mut self, panel_id: &str, defaults: HashMap<String, serde_json::Value>) {
        self.panels.insert(panel_content_id(panel_id), defaults);
    }

    /// A panel's whole scope, if it has one.
    /// Every panel's own scope, keyed by content id. The evaluation context
    /// carries only the ACTIVE panel's, so a caller asking "did a batch change
    /// any state?" reads this too (`panel_behavior::run_batch`).
    pub fn panel_scopes(&self) -> &HashMap<String, HashMap<String, serde_json::Value>> {
        &self.panels
    }

    pub fn panel_scope(&self, panel_id: &str) -> Option<&HashMap<String, serde_json::Value>> {
        self.panels.get(&panel_content_id(panel_id))
    }

    /// True once `panel_id` has a scope, even an empty one.
    pub fn has_panel(&self, panel_id: &str) -> bool {
        self.panels.contains_key(&panel_content_id(panel_id))
    }

    pub fn get_panel(&self, panel_id: &str, key: &str) -> &serde_json::Value {
        self.panels.get(&panel_content_id(panel_id))
            .and_then(|p| p.get(key))
            .unwrap_or(&serde_json::Value::Null)
    }

    /// Write a key in a panel's own scope. A panel with no scope is not
    /// written, and the write is not reported.
    pub fn set_panel(&mut self, panel_id: &str, key: &str, value: serde_json::Value) {
        if let Some(scope) = self.panels.get_mut(&panel_content_id(panel_id)) {
            scope.insert(key.to_string(), value);
            self.journal_panel_write(panel_id, key);
        }
    }

    pub fn set_active_panel(&mut self, panel_id: Option<&str>) {
        self.active_panel = panel_id.map(panel_content_id);
    }

    pub fn active_panel_id(&self) -> Option<&str> {
        self.active_panel.as_deref()
    }

    pub fn destroy_panel(&mut self, panel_id: &str) {
        let panel_id = panel_content_id(panel_id);
        self.panels.remove(&panel_id);
        if self.active_panel.as_deref() == Some(panel_id.as_str()) {
            self.active_panel = None;
        }
    }

    // ── Tool state ───────────────────────────────────────
    //
    // Parallels `panel` scope but keyed by tool id (e.g. "selection").
    // YAML tool handlers write to `$tool.<id>.<key>`; the `set` effect
    // routes those targets here via [`set_tool`], and `eval_context`
    // exposes them under the `tool` key so expressions like
    // `$tool.selection.mode == "marquee"` resolve.

    /// Seed a tool's state namespace with `defaults` — typically the
    /// initial values declared in the tool's YAML `state:` block. Call
    /// once when a tool is registered.
    pub fn init_tool(&mut self, tool_id: &str, defaults: HashMap<String, serde_json::Value>) {
        self.tools.insert(tool_id.to_string(), defaults);
    }

    pub fn get_tool(&self, tool_id: &str, key: &str) -> &serde_json::Value {
        self.tools
            .get(tool_id)
            .and_then(|t| t.get(key))
            .unwrap_or(&serde_json::Value::Null)
    }

    pub fn set_tool(&mut self, tool_id: &str, key: &str, value: serde_json::Value) {
        // Create the tool namespace on first write — less friction for
        // callers that haven't explicitly run init_tool. Mirrors Flask
        // which auto-creates intermediates on dotted-path set().
        self.tools
            .entry(tool_id.to_string())
            .or_default()
            .insert(key.to_string(), value);
    }

    pub fn destroy_tool(&mut self, tool_id: &str) {
        self.tools.remove(tool_id);
    }

    /// Return the whole tool scope (for tests / inspection). The returned
    /// map is keyed by tool id; inner maps are key → value.
    pub fn tool_scopes(&self) -> &HashMap<String, HashMap<String, serde_json::Value>> {
        &self.tools
    }

    // ── List operations ──────────────────────────────────

    pub fn list_push(
        &mut self, panel_id: &str, key: &str, value: serde_json::Value,
        unique: bool, max_length: Option<usize>,
    ) {
        let scope = match self.panels.get_mut(&panel_content_id(panel_id)) {
            Some(s) => s,
            None => return,
        };
        let lst = scope.entry(key.to_string())
            .or_insert_with(|| serde_json::Value::Array(vec![]));
        if let serde_json::Value::Array(arr) = lst {
            if unique {
                arr.retain(|item| item != &value);
            }
            arr.insert(0, value);
            if let Some(max) = max_length {
                arr.truncate(max);
            }
            self.journal_panel_write(panel_id, key);
        }
    }

    /// Add `value` to a panel-state list, or remove its FIRST occurrence if
    /// present: set membership, the checkbox primitive (council Q3.2).
    /// Appends, never prepends, so the order is stable. A key holding no list
    /// starts from an empty one. Mirrors the reference's
    /// `StateStore.list_toggle`, which removes with Python's `list.remove`
    /// (the first occurrence only, never every one).
    pub fn list_toggle(&mut self, panel_id: &str, key: &str, value: serde_json::Value) {
        self.list_toggle_keyed(panel_id, key, value, None, None, None);
    }

    /// [`Self::list_toggle`] with the keyed form (the brush-library design,
    /// A.1): with `key_field`, membership is `item[key_field] == value` over a
    /// list of objects and the item added is `{key_field: value}` beside the
    /// YAML-literal `insert` fields. See [`toggle_member`].
    pub fn list_toggle_keyed(&mut self, panel_id: &str, key: &str, value: serde_json::Value,
                             key_field: Option<&str>,
                             insert: Option<&serde_json::Map<String, serde_json::Value>>,
                             flip: Option<&str>) {
        let scope = match self.panels.get_mut(&panel_content_id(panel_id)) {
            Some(s) => s,
            None => return,
        };
        let mut arr = match scope.get(key) {
            Some(serde_json::Value::Array(a)) => a.clone(),
            _ => vec![],
        };
        toggle_member(&mut arr, value, key_field, insert, flip);
        scope.insert(key.to_string(), serde_json::Value::Array(arr));
        self.journal_panel_write(panel_id, key);
    }

    // ── Context for expression evaluation ────────────────

    /// Build a serde_json::Value context for the expression evaluator.
    /// When a dialog is open, includes "dialog" and "param" keys.
    pub fn eval_context(&self) -> serde_json::Value {
        serde_json::Value::Object(self.eval_context_named(None))
    }

    /// [`Self::eval_context`] for the expressions `names` was read from: what
    /// they name of it. All of it for None.
    pub(crate) fn eval_context_named(&self, names: Option<&super::named_scope::Names>) -> serde_json::Map<String, serde_json::Value> {
        use serde_json::{Map, Value};
        let root = |r: &str| names.is_none_or(|n| n.root(r));
        let key = |r: &str, k: &str| names.is_none_or(|n| n.key(r, k));
        let part = |r: &str, of: &HashMap<String, Value>| Value::Object(
            of.iter().filter(|(k, _)| key(r, k)).map(|(k, v)| (k.clone(), v.clone())).collect());
        let mut ctx = Map::new();

        // Global state
        if root("state") {
            ctx.insert("state".to_string(), part("state", &self.state));
        }

        // Active panel state
        if root("panel") {
            let panel = self.active_panel.as_ref().and_then(|pid| self.panels.get(pid));
            ctx.insert("panel".to_string(), panel.map_or_else(|| Value::Object(Map::new()), |p| part("panel", p)));
        }

        // Tool state — one nested object per registered tool. Expressions
        // read this as `tool.<id>.<key>`.
        if root("tool") {
            let tools = self.tools.iter().filter(|(tid, _)| key("tool", tid))
                .map(|(tid, scope)| (tid.clone(), Value::Object(scope.iter().map(|(k, v)| (k.clone(), v.clone())).collect())));
            ctx.insert("tool".to_string(), Value::Object(tools.collect()));
        }

        // The data namespace (brush_libraries, swatch_libraries), so a dialog
        // init or an action reads `data.*` from the store the library effects
        // write, as `state_store.py` does. Until 2026-10-15 no port's context
        // carried it, so Brush Options' edit-mode inits were null everywhere.
        // An unseeded store reads as `{}`, the reference's default.
        if root("data") {
            ctx.insert("data".to_string(), match &self.data {
                Value::Null => Value::Object(Map::new()),
                Value::Object(m) => Value::Object(m.iter().filter(|(k, _)| key("data", k)).map(|(k, v)| (k.clone(), v.clone())).collect()),
                other => other.clone(),
            });
        }

        // Dialog state, with every `get` evaluated so a derived key (the
        // Color Picker's and Swatch Options' r/g/b/h/s/b/c/m/y/k/hex) reads
        // its computed value beside the stored ones, as the reference's
        // `eval_context` does. Until 2026-10-25 the store kept no props, so
        // on the engine route every derived dialog field read null.
        if let Some(dialog) = self.dialog.as_ref().filter(|_| root("dialog")) {
            let mut fields = part("dialog", dialog);
            let getters = self.dialog_props.iter().filter(|(k, _)| key("dialog", k))
                .filter_map(|(k, prop)| Some((k, prop.get("get")?.as_str()?)));
            let mut local = None;
            for (k, get) in getters {
                let local = local.get_or_insert_with(|| Value::Object(self.dialog_local_scope()));
                fields[k.as_str()] = super::effects::value_to_json(&super::expr::eval(get, local));
            }
            ctx.insert("dialog".to_string(), fields);
        }

        // Dialog params
        if let Some(params) = self.dialog_params.as_ref().filter(|_| root("param")) {
            ctx.insert("param".to_string(), part("param", params));
        }

        ctx
    }
}

/// The set-membership law `list_toggle` writes, shared by the store's route
/// and the web renderer's (one law, two callers). Without `key_field`, the
/// FIRST item equal to `value` is removed, else `value` is appended (the
/// reference's `list.remove` / `append`). With `key_field` (the keyed form,
/// brush-library design A.1), the first OBJECT item whose `key_field` equals
/// `value` is removed, else `{key_field: value}` is appended beside the
/// YAML-literal `insert` fields, the key winning over a same-named field. A
/// non-object item never matches the keyed form. With `flip` too, the matched
/// item stays and that field of it is turned over: true becomes false, anything
/// else true; with no match nothing changes. Mirrors the reference's
/// `StateStore.list_toggle` and Swift's keyed arm.
pub fn toggle_member(list: &mut Vec<serde_json::Value>, value: serde_json::Value,
                     key_field: Option<&str>,
                     insert: Option<&serde_json::Map<String, serde_json::Value>>,
                     flip: Option<&str>) {
    match key_field {
        Some(k) => {
            let at = list.iter().position(|it| it.as_object().and_then(|o| o.get(k)) == Some(&value));
            if let Some(field) = flip {
                if let Some(item) = at.and_then(|i| list[i].as_object_mut()) {
                    let was = item.get(field).and_then(serde_json::Value::as_bool).unwrap_or(false);
                    item.insert(field.to_string(), serde_json::Value::Bool(!was));
                }
                return;
            }
            match at {
                Some(i) => { list.remove(i); }
                None => {
                    let mut item = insert.cloned().unwrap_or_default();
                    item.insert(k.to_string(), value);
                    list.push(serde_json::Value::Object(item));
                }
            }
        }
        None => match list.iter().position(|it| it == &value) {
            Some(i) => { list.remove(i); }
            None => list.push(value),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dialog's derived properties (the reference's `_dialog_props`): a
    /// `get` reads in `eval_context`, a `set` writes through its lambda, a
    /// `get` with no `set` refuses a write, and a nested dialog keeps its
    /// parent's props under it.
    fn props_rgb() -> HashMap<String, serde_json::Value> {
        [
            ("r".to_string(), serde_json::json!({"get": "rgb_r(color)",
                "set": "fun v -> color <- rgb(v, rgb_g(color), rgb_b(color))"})),
            ("hex".to_string(), serde_json::json!({"get": "hex(color)"})),
        ].into()
    }

    #[test]
    fn a_dialog_getter_reads_in_the_eval_context() {
        let mut store = StateStore::new();
        store.init_dialog_with_props("so", [("color".to_string(), serde_json::json!("#0000cc"))].into(), None, props_rgb());
        let ctx = store.eval_context();
        assert_eq!(ctx["dialog"]["hex"], serde_json::json!("0000cc"));
        assert_eq!(ctx["dialog"]["r"].as_f64(), Some(0.0));
        assert_eq!(ctx["dialog"]["color"], serde_json::json!("#0000cc"), "the stored value stays");
    }

    #[test]
    fn a_dialog_setter_writes_through_its_lambda_and_a_bare_getter_is_read_only() {
        let mut store = StateStore::new();
        store.init_dialog_with_props("so", [("color".to_string(), serde_json::json!("#0000cc"))].into(), None, props_rgb());
        store.set_dialog("r", serde_json::json!(255));
        assert_eq!(store.get_dialog("color"), &serde_json::json!("#ff00cc"));
        assert!(store.get_dialog("r").is_null(), "a derived key is not stored");
        store.set_dialog("hex", serde_json::json!("123456"));
        assert_eq!(store.get_dialog("color"), &serde_json::json!("#ff00cc"), "hex has no set");
        assert!(store.get_dialog("hex").is_null());
    }

    #[test]
    fn a_nested_dialog_keeps_its_parents_props() {
        let mut store = StateStore::new();
        store.init_dialog_with_props("so", [("color".to_string(), serde_json::json!("#0000cc"))].into(), None, props_rgb());
        store.push_dialog(Some("color".to_string()));
        store.init_dialog("child", [("x".to_string(), serde_json::json!(1))].into(), None);
        assert!(store.eval_context()["dialog"].get("hex").is_none(), "the child has no hex");
        store.close_dialog();
        assert_eq!(store.eval_context()["dialog"]["hex"], serde_json::json!("0000cc"), "the parent's getter is back");
        store.close_dialog();
        store.init_dialog("other", HashMap::new(), None);
        assert!(store.eval_context()["dialog"].get("hex").is_none(), "a closed dialog's props do not leak");
    }

    #[test]
    fn the_eval_context_carries_the_data_namespace() {
        let mut store = StateStore::new();
        assert_eq!(store.eval_context()["data"], serde_json::json!({}), "unseeded reads as {{}}");
        store.set_data(serde_json::json!({"brush_libraries": {"x": {"brushes": []}}}));
        assert_eq!(store.eval_context()["data"], serde_json::json!({"brush_libraries": {"x": {"brushes": []}}}));
    }

    #[test]
    fn get_set() {
        let mut store = StateStore::new();
        store.set("x", serde_json::json!(5));
        assert_eq!(store.get("x"), &serde_json::json!(5));
    }

    #[test]
    fn missing_returns_null() {
        let store = StateStore::new();
        assert_eq!(store.get("missing"), &serde_json::Value::Null);
    }

    #[test]
    fn panel_scoping() {
        let mut store = StateStore::new();
        let mut c = HashMap::new();
        c.insert("mode".to_string(), serde_json::json!("hsb"));
        store.init_panel("color", c);

        let mut s = HashMap::new();
        s.insert("mode".to_string(), serde_json::json!("grid"));
        store.init_panel("swatches", s);

        assert_eq!(store.get_panel("color", "mode"), &serde_json::json!("hsb"));
        assert_eq!(store.get_panel("swatches", "mode"), &serde_json::json!("grid"));
    }

    #[test]
    fn eval_context_includes_panel() {
        let mut store = StateStore::new();
        store.set("fill_color", serde_json::json!("#ff0000"));
        let mut c = HashMap::new();
        c.insert("mode".to_string(), serde_json::json!("hsb"));
        store.init_panel("color", c);
        store.set_active_panel(Some("color"));

        let ctx = store.eval_context();
        assert_eq!(ctx["state"]["fill_color"], serde_json::json!("#ff0000"));
        assert_eq!(ctx["panel"]["mode"], serde_json::json!("hsb"));
    }

    #[test]
    fn list_push_unique() {
        let mut store = StateStore::new();
        let mut c = HashMap::new();
        c.insert("recent".to_string(), serde_json::json!(["a", "b", "c"]));
        store.init_panel("color", c);

        store.list_push("color", "recent", serde_json::json!("b"), true, Some(3));
        let result = store.get_panel("color", "recent");
        assert_eq!(result, &serde_json::json!(["b", "a", "c"]));
    }

    #[test]
    fn destroy_panel() {
        let mut store = StateStore::new();
        let mut c = HashMap::new();
        c.insert("x".to_string(), serde_json::json!(1));
        store.init_panel("test", c);
        store.destroy_panel("test");
        assert_eq!(store.get_panel("test", "x"), &serde_json::Value::Null);
    }

    #[test]
    fn dialog_init_and_get() {
        let mut store = StateStore::new();
        let mut defaults = HashMap::new();
        defaults.insert("h".to_string(), serde_json::json!(0));
        defaults.insert("color".to_string(), serde_json::json!("#ffffff"));
        let mut params = HashMap::new();
        params.insert("target".to_string(), serde_json::json!("fill"));
        store.init_dialog("color_picker", defaults, Some(params));
        assert_eq!(store.dialog_id(), Some("color_picker"));
        assert_eq!(store.get_dialog("h"), &serde_json::json!(0));
        assert_eq!(store.get_dialog("color"), &serde_json::json!("#ffffff"));
        assert_eq!(
            store.dialog_params().unwrap().get("target"),
            Some(&serde_json::json!("fill"))
        );
    }

    #[test]
    fn dialog_set() {
        let mut store = StateStore::new();
        let mut defaults = HashMap::new();
        defaults.insert("name".to_string(), serde_json::json!(""));
        store.init_dialog("test", defaults, None);
        store.set_dialog("name", serde_json::json!("hello"));
        assert_eq!(store.get_dialog("name"), &serde_json::json!("hello"));
    }

    #[test]
    fn dialog_close() {
        let mut store = StateStore::new();
        let mut defaults = HashMap::new();
        defaults.insert("x".to_string(), serde_json::json!(1));
        store.init_dialog("test", defaults, None);
        store.close_dialog();
        assert_eq!(store.dialog_id(), None);
        assert_eq!(store.get_dialog("x"), &serde_json::Value::Null);
    }

    #[test]
    fn eval_context_with_dialog() {
        let mut store = StateStore::new();
        store.set("fill_color", serde_json::json!("#ff0000"));
        let mut defaults = HashMap::new();
        defaults.insert("h".to_string(), serde_json::json!(180));
        let mut params = HashMap::new();
        params.insert("target".to_string(), serde_json::json!("fill"));
        store.init_dialog("picker", defaults, Some(params));
        let ctx = store.eval_context();
        assert_eq!(ctx["state"]["fill_color"], serde_json::json!("#ff0000"));
        assert_eq!(ctx["dialog"]["h"], serde_json::json!(180));
        assert_eq!(ctx["param"]["target"], serde_json::json!("fill"));
    }

    #[test]
    fn eval_context_no_dialog() {
        let store = StateStore::new();
        let ctx = store.eval_context();
        assert!(ctx.get("dialog").is_none());
        assert!(ctx.get("param").is_none());
    }

    #[test]
    fn dialog_and_panel_coexist() {
        let mut store = StateStore::new();
        let mut panel = HashMap::new();
        panel.insert("mode".to_string(), serde_json::json!("hsb"));
        store.init_panel("color", panel);
        store.set_active_panel(Some("color"));
        let mut dialog = HashMap::new();
        dialog.insert("h".to_string(), serde_json::json!(270));
        store.init_dialog("picker", dialog, None);
        let ctx = store.eval_context();
        assert_eq!(ctx["panel"]["mode"], serde_json::json!("hsb"));
        assert_eq!(ctx["dialog"]["h"], serde_json::json!(270));
    }

    // ── Preview snapshot/restore (Phase 0) ─────────────────────────
    //
    // capture_dialog_snapshot copies the current value of every state key
    // referenced by a dialog's preview_targets. Phase 0 supports only
    // top-level state keys (no path traversal); deep paths are skipped
    // and will be added in Phase 8/9 alongside their first real consumer.

    #[test]
    fn dialog_snapshot_capture_and_get() {
        let mut store = StateStore::new();
        store.set("left_indent", serde_json::json!(12));
        store.set("right_indent", serde_json::json!(0));
        let mut targets = HashMap::new();
        targets.insert("dlg_left".to_string(), "left_indent".to_string());
        targets.insert("dlg_right".to_string(), "right_indent".to_string());
        store.capture_dialog_snapshot(&targets);
        let snap = store.dialog_snapshot().expect("snapshot should be present");
        assert_eq!(snap.get("left_indent"), Some(&serde_json::json!(12)));
        assert_eq!(snap.get("right_indent"), Some(&serde_json::json!(0)));
        assert!(store.has_dialog_snapshot());
    }

    #[test]
    fn dialog_snapshot_clear_drops_it() {
        let mut store = StateStore::new();
        store.set("x", serde_json::json!(1));
        let mut targets = HashMap::new();
        targets.insert("k".to_string(), "x".to_string());
        store.capture_dialog_snapshot(&targets);
        assert!(store.has_dialog_snapshot());
        store.clear_dialog_snapshot();
        assert!(!store.has_dialog_snapshot());
        assert!(store.dialog_snapshot().is_none());
    }

    #[test]
    fn dialog_snapshot_skips_deep_paths_for_phase0() {
        let mut store = StateStore::new();
        store.set("flat", serde_json::json!(1));
        let mut targets = HashMap::new();
        targets.insert("a".to_string(), "flat".to_string());
        targets.insert("b".to_string(), "selection.deep.path".to_string());
        store.capture_dialog_snapshot(&targets);
        let snap = store.dialog_snapshot().expect("snapshot should be present");
        assert!(snap.contains_key("flat"));
        assert!(!snap.contains_key("selection.deep.path"));
    }
}
