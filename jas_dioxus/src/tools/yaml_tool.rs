//! YAML-driven canvas tool.
//!
//! Parses a tool spec from `workspace/tools/*.yaml` (via the compiled
//! `workspace.json`) into a [`ToolSpec`], then implements the
//! [`CanvasTool`] trait by routing native events through the YAML
//! handlers declared in the spec.
//!
//! Rust YAML tool runtime (see RUST_TOOL_RUNTIME.md): both event dispatch
//! through [`CanvasTool`] and overlay rendering are implemented — the spec's
//! overlay declarations dispatch through `draw_overlay` (all 16 render types).

use std::collections::HashMap;

use crate::painter::overlay_ctx::OverlayCtx;

use crate::document::model::Model;
use crate::interpreter::doc_primitives;
use crate::interpreter::effects::{run_effects_hosted, EffectHost};
use crate::interpreter::state_store::StateStore;
use crate::tools::tool::{CanvasTool, KeyMods};

/// Parsed shape of a tool YAML spec.
///
/// Holds enough to drive event dispatch and overlay rendering: the
/// tool id, the per-tool state defaults, the handler dispatch table
/// (keyed by `on_<event>` name), and an optional overlay spec. Pure
/// data — no evaluator or model references.
#[derive(Debug, Clone)]
pub struct ToolSpec {
    pub id: String,
    pub cursor: Option<String>,
    pub menu_label: Option<String>,
    pub shortcut: Option<String>,
    /// Keys this tool's `on_keydown` takes BEFORE the app's shortcuts
    /// (`claims_keys:`), because the handler owns their fall-through: the
    /// Artboard tool's Delete deletes the panel-selected artboards, else
    /// dispatches `delete_selection` itself (ARTBOARD_TOOL.md §Delete
    /// behavior). A YAML tool reports every key handled, so without the
    /// list no route could tell which keys it means.
    pub claims_keys: Vec<String>,
    /// An expression over the tool's state (`claims_keys_if:`): while it is
    /// false the keys are the app's. None: always.
    pub claims_keys_if: Option<String>,
    /// Shift or Alt pressed or let go while the pointer rests runs the last
    /// move again with the keys as they are now (`follows_modifiers:`, see
    /// [`CanvasTool::move_to_repeat`]).
    pub follows_modifiers: bool,
    /// What the tool lets catch, entry by entry (`snap:`, see
    /// `specification/SNAPPING.md`, *For the tools*).
    pub snap: Vec<serde_json::Value>,
    /// Initial values for `$tool.<id>.<var>` state, keyed by variable
    /// name. Applied via [`StateStore::init_tool`] when a YamlTool is
    /// registered; handlers read and write them via scope-routed `set:`
    /// effects (see `interpreter::effects`).
    pub state_defaults: HashMap<String, serde_json::Value>,
    /// Event handlers keyed by event name (`on_enter`, `on_leave`,
    /// `on_mousedown`, `on_mousemove`, `on_mouseup`, `on_keydown`, …).
    /// Each value is the raw effect list — dispatched through
    /// `interpreter::effects::run_effects` on the corresponding event.
    pub handlers: HashMap<String, Vec<serde_json::Value>>,
    /// Overlay declarations. Most tools have zero or one entry; the
    /// transform-tool family (Scale / Rotate / Shear) uses a list to
    /// layer the reference-point cross over the drag-time bbox ghost.
    /// Each entry is rendered in order; each entry's `guard` is
    /// evaluated independently.
    pub overlay: Vec<OverlaySpec>,
}

/// Tool-overlay declaration — a guard expression plus a render dict.
#[derive(Debug, Clone)]
pub struct OverlaySpec {
    /// Expression that must evaluate truthy for the overlay to draw.
    /// `None` means always draw.
    pub guard: Option<String>,
    /// The `render:` subtree. Shape depends on the overlay type
    /// (`{ type: rect, x, y, width, height, style }` etc.). Kept as
    /// raw JSON so the renderer can evolve without reshaping this struct.
    pub render: serde_json::Value,
}

impl ToolSpec {
    /// Parse a single tool spec, typically loaded from
    /// `workspace.json` under `tools.<id>`. Returns `None` if the spec
    /// is missing its `id`, which is the only required field.
    pub fn from_workspace_tool(spec: &serde_json::Value) -> Option<Self> {
        let id = spec.get("id")?.as_str()?.to_string();
        let cursor = spec
            .get("cursor")
            .and_then(|v| v.as_str())
            .map(String::from);
        let menu_label = spec
            .get("menu_label")
            .and_then(|v| v.as_str())
            .map(String::from);
        let shortcut = spec
            .get("shortcut")
            .and_then(|v| v.as_str())
            .map(String::from);
        let claims_keys = spec
            .get("claims_keys")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|k| k.as_str().map(String::from)).collect())
            .unwrap_or_default();
        let claims_keys_if = spec.get("claims_keys_if").and_then(|v| v.as_str()).map(String::from);
        let follows_modifiers = spec.get("follows_modifiers").and_then(|v| v.as_bool()).unwrap_or(false);
        let state_defaults = parse_state_defaults(spec.get("state"));
        let handlers = parse_handlers(spec.get("handlers"));
        let overlay = parse_overlay(spec.get("overlay"));
        Some(Self {
            id,
            cursor,
            menu_label,
            shortcut,
            claims_keys,
            claims_keys_if,
            follows_modifiers,
            snap: spec.get("snap").and_then(|v| v.as_array()).cloned().unwrap_or_default(),
            state_defaults,
            handlers,
            overlay,
        })
    }

    /// Fetch a handler by event name (e.g. `"on_mousedown"`). Returns
    /// an empty slice when the event has no declared handler — the
    /// caller treats that as a no-op.
    pub fn handler(&self, event_name: &str) -> &[serde_json::Value] {
        self.handlers
            .get(event_name)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }
}

fn parse_state_defaults(
    val: Option<&serde_json::Value>,
) -> HashMap<String, serde_json::Value> {
    let mut out = HashMap::new();
    if let Some(serde_json::Value::Object(map)) = val {
        for (key, defn) in map {
            // Each state entry is either `<key>: <scalar>` (shorthand)
            // or `<key>: { default: <value>, enum?: [...] }` (long form).
            let default = if let serde_json::Value::Object(d) = defn {
                d.get("default").cloned().unwrap_or(serde_json::Value::Null)
            } else {
                defn.clone()
            };
            out.insert(key.clone(), default);
        }
    }
    out
}

fn parse_handlers(
    val: Option<&serde_json::Value>,
) -> HashMap<String, Vec<serde_json::Value>> {
    let mut out = HashMap::new();
    if let Some(serde_json::Value::Object(map)) = val {
        for (name, effects) in map {
            if let serde_json::Value::Array(effs) = effects {
                out.insert(name.clone(), effs.clone());
            }
        }
    }
    out
}

fn parse_overlay_entry(obj: &serde_json::Map<String, serde_json::Value>) -> Option<OverlaySpec> {
    let guard = obj
        .get("if")
        .and_then(|v| v.as_str())
        .map(String::from);
    let render = obj.get("render")?.clone();
    Some(OverlaySpec { guard, render })
}

fn parse_overlay(val: Option<&serde_json::Value>) -> Vec<OverlaySpec> {
    let Some(v) = val else { return Vec::new(); };
    // Accept either a single {if, render} object (most tools) or a
    // list of such objects (transform-tool family). Both forms
    // produce the same Vec<OverlaySpec> downstream.
    if let Some(obj) = v.as_object() {
        if let Some(spec) = parse_overlay_entry(obj) {
            return vec![spec];
        }
        return Vec::new();
    }
    if let Some(arr) = v.as_array() {
        return arr.iter()
            .filter_map(|item| item.as_object().and_then(parse_overlay_entry))
            .collect();
    }
    Vec::new()
}

/// YAML-driven tool. Holds a parsed [`ToolSpec`] and a private
/// [`StateStore`] seeded with the tool's state defaults. Each
/// [`CanvasTool`] method builds the corresponding `$event` scope,
/// registers the current document for doc-aware primitives, and
/// dispatches the matching handler list through `run_effects`.
///
/// The store is self-contained — state mutations persist between
/// calls on this tool's own store only, not on a global app store.
/// Phase 5 (or a pre-Phase-5 integration) will decide whether to
/// share a store with AppState; for now the self-contained layout
/// matches the Phase 4 test plan (run Selection tests directly
/// against `YamlTool::from_spec`).
pub struct YamlTool {
    spec: ToolSpec,
    store: StateStore,
    /// Document facts the HOST knows and this tool's private store does not
    /// (the Artboards panel's selection), merged into every dispatch's
    /// `active_document`. Set by [`CanvasTool::set_document_facts`], also while
    /// a frame is drawn, when the tool is only borrowed.
    document_facts: std::cell::RefCell<serde_json::Map<String, serde_json::Value>>,
    /// The app's `state.*` as the host last told it ([`BRIDGED_STATE_KEYS`]),
    /// kept beside the store for the same reason: a handler reads it through
    /// the store, and an overlay drawn since the last event reads it here.
    app_state: std::cell::RefCell<serde_json::Map<String, serde_json::Value>>,
    /// The last pointer event since the tool was taken: x, y, Shift, Alt, and
    /// whether the button is down. What [`CanvasTool::move_to_repeat`] repeats.
    last_pointer: Option<(f64, f64, bool, bool, bool)>,
    /// Whether snapping was on at that event, and how: its key is followed too.
    last_snapping: Option<crate::document::snap::Snapping>,
    /// What the drag catches on, and what shows it.
    snap: crate::tools::snapping::Snap,
}

impl YamlTool {
    /// Build a YamlTool from a parsed spec. Seeds the internal store
    /// with the spec's state defaults under `tool.<id>.*`.
    pub fn new(spec: ToolSpec) -> Self {
        let mut store = StateStore::new();
        store.init_tool(&spec.id, spec.state_defaults.clone());
        Self { spec, store, document_facts: Default::default(), app_state: Default::default(), last_pointer: None, last_snapping: None, snap: Default::default() }
    }

    /// Build directly from raw workspace spec JSON. Returns `None` when
    /// the spec fails to parse (missing id).
    pub fn from_workspace_tool(spec_json: &serde_json::Value) -> Option<Self> {
        ToolSpec::from_workspace_tool(spec_json).map(Self::new)
    }

    #[allow(dead_code)] // public API for future spec inspection; used in tests
    pub fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    /// Read a tool-local state value. Primary use: tests that want to
    /// observe what a handler wrote to `$tool.<id>.<key>`.
    #[allow(dead_code)] // used in tests; public for future introspection tooling
    pub fn tool_state(&self, key: &str) -> &serde_json::Value {
        self.store.get_tool(&self.spec.id, key)
    }

    /// Build the `$event` scope dict for a pointer event.
    ///
    /// `x` / `y` are viewport-pixel coordinates (relative to the
    /// canvas DOM element); they're what every overlay reads, since
    /// overlays draw post-restore in screen-space.
    ///
    /// `doc_x` / `doc_y` are the same point converted to document
    /// coordinates via the active view transform — what tool YAMLs
    /// must use when committing element geometry. With a centered
    /// artboard the view_offset is non-zero, so passing screen-space
    /// straight into `add_element` plants the element ~hundreds of
    /// pixels off-screen.
    fn pointer_event_payload(
        event_type: &str,
        x: f64,
        y: f64,
        shift: bool,
        alt: bool,
        model: &Model,
    ) -> serde_json::Value {
        let z = model.zoom_level;
        let doc_x = if z == 0.0 { x } else { (x - model.view_offset_x) / z };
        let doc_y = if z == 0.0 { y } else { (y - model.view_offset_y) / z };
        serde_json::json!({
            "type": event_type,
            "x": x,
            "y": y,
            "doc_x": doc_x,
            "doc_y": doc_y,
            "modifiers": {
                "shift": shift,
                "alt": alt,
                "ctrl": false,
                "meta": false,
            }
        })
    }

    /// Dispatch the handler for `event_name` (e.g. `"on_mousedown"`).
    /// Registers the Model's document for doc-aware primitives, runs
    /// the handler's effects, then drops the registration. No-op when
    /// the event is not declared on the spec.
    /// Build the `$active_document` scope dict for tool dispatch.
    ///
    /// Tools (notably Hand and Zoom) read view-state via
    /// `active_document.view_offset_x` / `view_offset_y` /
    /// `zoom_level` to capture pre-drag baselines. Without this
    /// the dispatch ctx has no `active_document` namespace and
    /// those references resolve to Null → 0.0, so the very first
    /// pan/zoom drag jumps from offset 0 instead of the current
    /// view position.
    ///
    /// `selection_orphan_count` is the reference-aware delete's question: a
    /// tool that dispatches `delete_selection` (the Artboard tool's Delete)
    /// runs its YAML here, and without the count the condition reads null and
    /// the delete would strand a live reference without asking.
    fn active_document_payload(model: &Model) -> serde_json::Value {
        let opts = &model.document().artboard_options;
        serde_json::json!({
            "view_offset_x": model.view_offset_x,
            "view_offset_y": model.view_offset_y,
            "zoom_level":    model.zoom_level,
            // G11: the innermost isolation entry, which the selection tool's
            // `hit_test(x, y, root)` scans inside (null when not isolated).
            "isolation_root": model.isolation_stack.last(),
            // A drawing tool's press asks it.
            "drawing_refused": model.drawing_refused(),
            "selection_orphan_count":
                crate::interpreter::document_views::selection_orphan_count(model.document()),
            "artboard_options": {
                "fade_region_outside_artboard": opts.fade_region_outside_artboard,
                "update_while_dragging": opts.update_while_dragging,
            },
        })
    }

    fn dispatch(
        &mut self,
        event_name: &str,
        event_payload: serde_json::Value,
        model: &mut Model,
    ) {
        let handler = self.spec.handler(event_name);
        if handler.is_empty() {
            return;
        }
        for (k, v) in self.app_state.borrow().iter() {
            self.store.set(k, v.clone());
        }
        // Tools can `dispatch:` workspace actions from their handlers
        // (e.g. zoom.yaml's on_mouseup fires `dispatch: { action:
        // zoom_in, params: {...} }` for click-to-zoom). Without the
        // actions catalog AND preferences in the eval ctx, those
        // dispatches silently no-op (or, worse, evaluate
        // `preferences.viewport.zoom_step` to Null/0.0 inside
        // doc.zoom.apply and clamp the model to min_zoom). Loading
        // here is cheap (Workspace::load() hits a OnceLock cache).
        let workspace = crate::interpreter::workspace::Workspace::load();
        let actions = workspace.as_ref().map(|ws| ws.actions());
        let preferences = crate::interpreter::preferences::current();
        let mut active_document = Self::active_document_payload(model);
        if let Some(o) = active_document.as_object_mut() {
            o.extend(self.document_facts.borrow().clone());
        }
        let ctx = serde_json::json!({
            "event": event_payload,
            "active_document": active_document,
            "preferences": preferences,
        });
        // Registration tears down on guard drop — handler panics still
        // leave the doc-primitive thread-local in a clean state.
        let _guard = doc_primitives::register_document_at(model.document().clone(), model.zoom_level);
        // Clone handler to drop the borrow on self.spec; run_effects
        // wants &mut self.store.
        let effects = handler.to_vec();
        // OP_LOG.md §9 (Increment 3b-B): the real tool on_event dispatch site —
        // name the production transaction with the tool's event-handler verb
        // (e.g. "selection on_mousemove") so the journal's `name=None`
        // legibility hole is closed for every gesture, not just the three
        // op-journaled verbs. This is where the marquee / drag / copy gestures
        // that emit select_in_rect / translate_selection / copy_selection
        // originate, with the REAL StateStore (not renderer.rs's throwaway one).
        let action_name = format!("{} {}", self.spec.id, event_name);
        model.gesture_event(|model| run_effects_hosted(
            &effects,
            &ctx,
            &mut self.store,
            Some(model),
            actions,
            // A tool's `open_dialog` (Scale/Rotate/Shear Options, Artboard
            // Options) resolves against the real dialog table and opens in
            // this store; the host takes it with `take_opened_dialog`.
            workspace.as_ref().map(|ws| ws.dialogs()),
            Some(action_name.as_str()),
            &mut ToolHost,
        ));
    }
}

/// The host a YAML tool's handlers run under. It declines every effect key and
/// claims no action: a dispatched action runs its YAML (`delete_selection`,
/// which the Artboard tool's Delete falls through to, asks through
/// `active_document.selection_orphan_count`). A dialog that YAML opens lands in
/// the tool's store, where the host's `take_opened_dialog` takes it.
struct ToolHost;

impl EffectHost for ToolHost {
    fn run(&mut self, _key: &str, _arg: &serde_json::Value, _store: &mut StateStore,
           _model: Option<&mut Model>) -> bool {
        false
    }

}

/// App-level `state.*` keys bridged into a tool's self-contained store
/// before each event dispatch (via `sync_global_state`) so commit-effects
/// read live document values instead of the tool store's empty defaults.
/// This is an ALLOWLIST: keys a tool's own handlers WRITE to the global
/// namespace (e.g. `transform_reference_point`) are deliberately absent so
/// the bridge can never clobber a mid-gesture handler write. The set must
/// stay identical across all four apps for cross-language equivalence.
pub(crate) const BRIDGED_STATE_KEYS: &[&str] = &[
    // Which paint the Gradient tool edits (GRADIENT_TOOL.md).
    "fill_on_top",
    "fill_color",
    "stroke_color",
    "stroke_brush",
    "stroke_brush_overrides",
    "blob_brush_size",
    "blob_brush_angle",
    "blob_brush_roundness",
    "blob_brush_fidelity",
    "blob_brush_keep_selected",
    "blob_brush_merge_only_with_selection",
    // Paintbrush tool options (state.paintbrush_*). All declared in
    // state.yaml; none are handler-written (the runtime edit state is
    // tool-scoped tool.paintbrush.*), so they are safe to bridge. Without
    // these the live paintbrush commits with fit_error=0 (no smoothing),
    // ignores fill_new_strokes, and the Alt-edit threshold collapses to 0.
    "paintbrush_fidelity",
    "paintbrush_fill_new_strokes",
    "paintbrush_keep_selected",
    "paintbrush_edit_selected_paths",
    "paintbrush_edit_within",
    // Magic Wand tool options (state.magic_wand_*). All declared in
    // state.yaml; none are handler-written (the wand is a single-click
    // tool with no tool-scoped state), so they are safe to bridge.
    // Without these the live wand commits against MagicWandConfig::
    // default() and IGNORES every Magic Wand Panel adjustment — a user
    // who tightens the fill tolerance or unchecks Fill Color sees no
    // effect on the next click. Same self-contained-store disconnect
    // the blob/paintbrush fill bug had. See MAGIC_WAND_TOOL.md.
    "magic_wand_fill_color",
    "magic_wand_fill_tolerance",
    "magic_wand_stroke_color",
    "magic_wand_stroke_tolerance",
    "magic_wand_stroke_weight",
    "magic_wand_stroke_weight_tolerance",
    "magic_wand_opacity",
    "magic_wand_opacity_tolerance",
    "magic_wand_blending_mode",
    // The options of the Scale tool (state.scale_*): a drag on the canvas
    // scales strokes and round corners, or not, as its dialog says.
    "scale_strokes",
    "scale_corners",
    // The stroke Weight, which the Paintbrush paints with when its brush has
    // no size of its own. The host lays the live Weight over the default.
    "stroke_width",
    // The Eyedropper's options (state.eyedropper_*). `eyedropper_cache` is
    // NOT here: the tool writes it itself.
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
];

impl CanvasTool for YamlTool {
    fn on_press(
        &mut self,
        model: &mut Model,
        x: f64,
        y: f64,
        shift: bool,
        alt: bool,
    ) {
        self.last_pointer = Some((x, y, shift, alt, true));
        model.begin_gesture();
        let mut payload = Self::pointer_event_payload("mousedown", x, y, shift, alt, model);
        let (press, kept) = self.caught(&mut payload, true, model);
        self.dispatch("on_mousedown", payload, model);
        if !self.spec.snap.is_empty() {
            self.snap.begin(press, kept, model);
        }
    }

    fn on_move(
        &mut self,
        model: &mut Model,
        x: f64,
        y: f64,
        shift: bool,
        alt: bool,
        dragging: bool,
    ) {
        self.last_pointer = Some((x, y, shift, alt, dragging));
        let mut payload = Self::pointer_event_payload("mousemove", x, y, shift, alt, model);
        // `dragging` is Rust-specific (Flask doesn't emit it), kept as
        // an extra scope field so YAML authors can opt into it.
        if let serde_json::Value::Object(ref mut map) = payload {
            map.insert(
                "dragging".to_string(),
                serde_json::Value::Bool(dragging),
            );
        }
        self.caught(&mut payload, false, model);
        self.dispatch("on_mousemove", payload, model);
        self.snap.handled(model);
    }

    fn on_release(
        &mut self,
        model: &mut Model,
        x: f64,
        y: f64,
        shift: bool,
        alt: bool,
    ) {
        self.last_pointer = Some((x, y, shift, alt, false));
        let mut payload = Self::pointer_event_payload("mouseup", x, y, shift, alt, model);
        self.caught(&mut payload, false, model);
        self.dispatch("on_mouseup", payload, model);
        self.snap.end();
        model.end_gesture();
    }

    fn activate(&mut self, model: &mut Model) {
        self.last_pointer = None;
        self.snap.forget();
        // Reset tool-local state to declared defaults, then fire on_enter.
        self.store
            .init_tool(&self.spec.id, self.spec.state_defaults.clone());
        let payload = serde_json::json!({ "type": "enter" });
        self.dispatch("on_enter", payload, model);
    }

    fn deactivate(&mut self, model: &mut Model) {
        let payload = serde_json::json!({ "type": "leave" });
        self.dispatch("on_leave", payload, model);
        self.snap.forget();
        model.end_gesture();
    }

    fn cursor_css_override(&self) -> Option<String> {
        let ctx = self.store.eval_context();
        let tool_state = ctx.get("tool").and_then(|t| t.get(&self.spec.id));
        cursor_for_yaml_tool_state(&self.spec.id, self.spec.cursor.as_deref(), tool_state)
    }

    fn on_double_click(&mut self, model: &mut Model, x: f64, y: f64) {
        // YAML handler key is `on_dblclick` to match the tool schema
        // (schema/tool.schema.json) — DOM / native frameworks also
        // use the shorter spelling.
        // `doc_x` / `doc_y` as a press carries them (`pointer_event_payload`):
        // the selection tool's double-click hit-tests in document space (G11).
        let z = model.zoom_level;
        let payload = serde_json::json!({
            "type": "dblclick",
            "x": x,
            "y": y,
            "doc_x": if z == 0.0 { x } else { (x - model.view_offset_x) / z },
            "doc_y": if z == 0.0 { y } else { (y - model.view_offset_y) / z },
        });
        self.dispatch("on_dblclick", payload, model);
    }

    fn on_key(&mut self, model: &mut Model, key: &str) -> bool {
        // Important: `workspace::keyboard` routes Escape / Enter via
        // `on_key`, not `on_key_event`. A YamlTool that only overrode
        // the latter would miss those keys entirely — found the hard
        // way when Escape-to-commit-pen-path stopped working in
        // dx serve. Dispatch here too, with empty modifiers.
        self.on_key_event(model, key, KeyMods::default())
    }

    fn take_opened_dialog(&mut self) -> Option<(String, serde_json::Map<String, serde_json::Value>)> {
        let id = self.store.dialog_id()?.to_string();
        let params: serde_json::Map<String, serde_json::Value> = self.store.dialog_params()
            .map(|p| p.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default();
        while self.store.dialog_id().is_some() {
            self.store.close_dialog();
        }
        Some((id, params))
    }

    fn set_document_facts(&self, facts: &serde_json::Value) {
        *self.document_facts.borrow_mut() = facts.as_object().cloned().unwrap_or_default();
    }

    fn move_to_repeat(&self, shift: bool, alt: bool, snapping: Option<crate::document::snap::Snapping>) -> Option<(f64, f64, bool)> {
        let (x, y, had_shift, had_alt, dragging) = self.last_pointer?;
        let other_keys = self.spec.follows_modifiers && (shift, alt) != (had_shift, had_alt);
        let catches_otherwise = !self.spec.snap.is_empty() && snapping.is_some() != self.last_snapping.is_some();
        (other_keys || catches_otherwise).then_some((x, y, dragging))
    }

    fn claims_key(&self, key: &str) -> bool {
        self.spec.claims_keys.iter().any(|k| k == key)
            && self.spec.claims_keys_if.as_ref()
                .is_none_or(|e| crate::interpreter::expr::eval(e, &self.store.eval_context()).to_bool())
    }

    fn on_key_event(
        &mut self,
        model: &mut Model,
        key: &str,
        mods: KeyMods,
    ) -> bool {
        // Dispatch to on_keydown if the spec declares one. Return
        // true to signal consumption when we did dispatch — false
        // otherwise so the host keeps bubbling the event (e.g. to
        // menu accelerators) when the tool's YAML doesn't handle it.
        if self.spec.handler("on_keydown").is_empty() {
            return false;
        }
        let payload = serde_json::json!({
            "type": "keydown",
            "key": key,
            "modifiers": {
                "shift": mods.shift,
                "alt":   mods.alt,
                "ctrl":  mods.ctrl,
                "meta":  mods.meta,
            },
        });
        self.dispatch("on_keydown", payload, model);
        if key == "Escape" {
            self.snap.end();
        }
        true
    }

    fn on_key_up(&mut self, model: &mut Model, key: &str) -> bool {
        // Mirrors on_key_event but for the matching keyup event. Used
        // by tools that need to react when a modifier (e.g. Alt for
        // the Zoom cursor) or other key is released. Modifiers aren't
        // wired through the trait signature; if a YAML handler needs
        // them, expose via on_key_up_event later.
        if self.spec.handler("on_keyup").is_empty() {
            return false;
        }
        let payload = serde_json::json!({
            "type": "keyup",
            "key": key,
        });
        self.dispatch("on_keyup", payload, model);
        true
    }

    fn draw_overlay(&self, model: &Model, ctx: &mut OverlayCtx) {
        self.draw_own_overlay(model, ctx);
        self.snap.draw(model, ctx);
    }

    fn drain_pending_panel_writes(
        &mut self,
    ) -> Vec<(String, String, serde_json::Value)> {
        // YAML-driven tools' effect handlers (e.g. doc.artboard.probe_hit)
        // queue panel-state writes on self.store; the canvas event
        // routing in workspace/app.rs drains and applies them after
        // each event dispatch. See ARTBOARD_TOOL.md §Selection coupling.
        self.store.drain_panel_state_writes()
    }

    fn sync_global_state(
        &self,
        state: &serde_json::Map<String, serde_json::Value>,
    ) {
        // Take an ALLOWLIST of app-level keys, for this tool's global
        // state.* namespace (never `tool.*`): `dispatch` puts them in the
        // store, so commit-effects read live values, and `draw_overlay`
        // reads them as they are. The
        // allowlist — not a denylist — is what keeps handler-owned
        // globals (e.g. transform_reference_point, written by the
        // scale/rotate/shear tools mid-gesture) from being clobbered:
        // they simply aren't in the set. See BLOB_BRUSH_TOOL.md.
        for k in BRIDGED_STATE_KEYS {
            if let Some(v) = state.get(*k) {
                self.app_state.borrow_mut().insert((*k).to_string(), v.clone());
            }
        }
    }
}

impl YamlTool {
    /// What the tool's expressions see now, outside a handler.
    fn sees(&self, model: &Model) -> serde_json::Value {
        let mut eval_ctx = self.store.eval_context();
        let mut active_document = Self::active_document_payload(model);
        if let Some(o) = active_document.as_object_mut() {
            o.extend(self.document_facts.borrow().clone());
        }
        if let Some(root) = eval_ctx.as_object_mut() {
            root.insert("active_document".into(), active_document);
            // A guard may read a preference, as a handler does (the Zoom tool's marquee).
            root.insert("preferences".into(), crate::interpreter::preferences::current());
            if let Some(state) = root.get_mut("state").and_then(|s| s.as_object_mut()) {
                state.extend(self.app_state.borrow().clone());
            }
        }
        eval_ctx
    }

    /// Put the caught place into the event, in both coordinates. Returns the
    /// pointer on the page and the place that the tool gets.
    fn caught(&mut self, event: &mut serde_json::Value, press: bool, model: &Model) -> ((f64, f64), (f64, f64)) {
        let number = |k: &str| event[k].as_f64().unwrap_or(0.0);
        let at = (number("doc_x"), number("doc_y"));
        self.last_snapping = model.snapping;
        if self.spec.snap.is_empty() {
            return (at, at);
        }
        let mut ctx = self.sees(model);
        ctx["event"] = event.clone();
        let _guard = doc_primitives::register_document_at(model.document().clone(), model.zoom_level);
        let pointer = crate::tools::snapping::Pointer { at, press, shift: event["modifiers"]["shift"].as_bool().unwrap_or(false) };
        let to = self.snap.place(&self.spec.snap, &ctx, &pointer, model);
        if to != at {
            let z = if model.zoom_level == 0.0 { 1.0 } else { model.zoom_level };
            event["doc_x"] = to.0.into();
            event["doc_y"] = to.1.into();
            event["x"] = (to.0 * z + model.view_offset_x).into();
            event["y"] = (to.1 * z + model.view_offset_y).into();
        }
        (at, to)
    }

    fn draw_own_overlay(&self, model: &Model, ctx: &mut OverlayCtx) {
        if self.spec.overlay.is_empty() {
            return;
        }
        // Document registration lets overlay expressions call
        // hit_test / selection_contains — same pattern as dispatch().
        let _guard = doc_primitives::register_document_at(model.document().clone(), model.zoom_level);
        let eval_ctx = self.sees(model);

        for overlay in &self.spec.overlay {
            // Guard: if present, must evaluate truthy for this overlay
            // layer to draw.
            if let Some(guard_expr) = &overlay.guard {
                let result = crate::interpreter::expr::eval(guard_expr, &eval_ctx);
                if !result.to_bool() {
                    continue;
                }
            }

            // Dispatch on `render.type`. Each entry renders independently.
            let render = &overlay.render;
            let render_type = render
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            match render_type {
                "rect" => draw_rect_overlay(ctx, render, &eval_ctx),
                "ellipse" => draw_ellipse_overlay(ctx, render, &eval_ctx),
                "line" => draw_line_overlay(ctx, render, &eval_ctx),
                "polygon" => draw_regular_polygon_overlay(ctx, render, &eval_ctx),
                "star" => draw_star_overlay(ctx, render, &eval_ctx),
                "buffer_polygon" => draw_buffer_polygon_overlay(ctx, render, model),
                "buffer_polyline" => draw_buffer_polyline_overlay(ctx, render, &eval_ctx, model),
                "pen_overlay" => draw_pen_overlay(ctx, render, &eval_ctx, model),
                "partial_selection_overlay" => {
                    draw_partial_selection_overlay(ctx, render, &eval_ctx, model);
                }
                "oval_cursor" => draw_oval_cursor_overlay(ctx, render, &eval_ctx, model),
                "cursor_color_chip" => draw_cursor_color_chip_overlay(ctx, render, &eval_ctx),
                "reference_point_cross" => {
                    draw_reference_point_cross(ctx, render, &eval_ctx, model);
                }
                "bbox_ghost" => {
                    draw_bbox_ghost(ctx, render, &eval_ctx, model);
                }
                "marquee_rect" => {
                    draw_marquee_rect_overlay(ctx, render, &eval_ctx);
                }
                "artboard_resize_handles" => {
                    draw_artboard_resize_handles(ctx, render, &eval_ctx, model);
                }
                "gradient_handles" => {
                    draw_gradient_handles(ctx, &eval_ctx, model);
                }
                "anchor_point_handles" => draw_anchor_point_handles(ctx, &eval_ctx, model),
                "selection_box" => {
                    let drawn = render.get("drawn").and_then(|v| v.as_str()).map(|e| crate::interpreter::effects::value_to_json(&crate::interpreter::expr::eval(e, &eval_ctx)));
                    draw_selection_box(ctx, drawn.as_ref(), model);
                }
                "gradient_line" => {
                    let at = |k: &str| eval_number_field(&eval_ctx, render.get(k));
                    draw_cased(ctx, &[(at("x1"), at("y1")), (at("x2"), at("y2"))], false, &[]);
                }
                "artboard_outline_preview" => {
                    draw_artboard_outline_preview(ctx, render, &eval_ctx, model);
                }
                _ => {
                    // Unrecognized type — skip silently, matching the
                    // lenient-mode convention used elsewhere.
                }
            }
        }
    }
}

/// Evaluate an overlay geometry field — accepts a string expression
/// or a JSON number literal. Missing / unparseable → 0.0.
fn eval_number_field(
    ctx: &serde_json::Value,
    field: Option<&serde_json::Value>,
) -> f64 {
    match field {
        None | Some(serde_json::Value::Null) => 0.0,
        Some(serde_json::Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(serde_json::Value::String(s)) => {
            match crate::interpreter::expr::eval(s, ctx) {
                crate::interpreter::expr_types::Value::Number(n) => n,
                _ => 0.0,
            }
        }
        _ => 0.0,
    }
}

/// Parse a CSS-like style string into the subset of properties the
/// overlay renderer understands.
///
/// Input example: `"stroke: #4a90d9; stroke-width: 1; fill: rgba(74,144,217,0.08);"`
///
/// Unknown properties and malformed rules are ignored — a lenient
/// parser keeps the overlay surface from growing brittle as authors
/// experiment with style variations.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct OverlayStyle {
    pub(crate) fill: Option<String>,
    pub(crate) stroke: Option<String>,
    pub(crate) stroke_width: Option<f64>,
    pub(crate) stroke_dasharray: Option<Vec<f64>>,
}

pub(crate) fn parse_style(s: &str) -> OverlayStyle {
    let mut style = OverlayStyle::default();
    for rule in s.split(';') {
        let rule = rule.trim();
        if rule.is_empty() {
            continue;
        }
        let Some((key, value)) = rule.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        match key {
            // SVG semantics: `fill: none` / `stroke: none` mean "skip
            // this paint", not "paint with the literal string 'none'".
            // Canvas2D's set_fill_style_str("none") silently fails and
            // leaves the previous fillStyle in place — the next
            // ctx.fill() then paints with whatever color was stale.
            "fill" if value == "none" => style.fill = None,
            "stroke" if value == "none" => style.stroke = None,
            "fill" => style.fill = Some(value.to_string()),
            "stroke" => style.stroke = Some(value.to_string()),
            "stroke-width" => style.stroke_width = value.parse().ok(),
            "stroke-dasharray" => {
                // Accept space- or comma-separated lengths, SVG style.
                let parts: Vec<f64> = value
                    .split(|c: char| c.is_whitespace() || c == ',')
                    .filter(|p| !p.is_empty())
                    .filter_map(|p| p.parse().ok())
                    .collect();
                if !parts.is_empty() {
                    style.stroke_dasharray = Some(parts);
                }
            }
            _ => {}
        }
    }
    style
}

/// Marquee zoom rectangle: thin dashed stroke between (x1, y1) and
/// (x2, y2). Used by the Zoom tool's drag overlay when scrubby_zoom
/// is off. Per ZOOM_TOOL.md §Drag — marquee zoom.
/// Draw the 8 resize handles on the single panel-selected artboard
/// per ARTBOARD_TOOL.md §Drag-to-resize. Handles render as 8 px
/// screen-space squares (white fill, blue border) at the four
/// corners and four edge midpoints. Coordinates are transformed
/// from the artboard's document-space bounds to viewport pixels via
/// model.zoom_level + model.view_offset_*.
fn draw_artboard_resize_handles(
    ctx: &mut OverlayCtx,
    render: &serde_json::Value,
    eval_ctx: &serde_json::Value,
    model: &crate::document::model::Model,
) {
    let id_expr = render
        .get("artboard_id")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let id_val = crate::interpreter::expr::eval(id_expr, eval_ctx);
    let id = match id_val {
        crate::interpreter::expr_types::Value::Str(s) => s,
        _ => return,
    };
    let doc = model.document();
    let Some(ab) = doc.artboards.iter().find(|a| a.id == id) else { return; };

    let zoom = model.zoom_level;
    let offx = model.view_offset_x;
    let offy = model.view_offset_y;
    let to_vp = |dx: f64, dy: f64| -> (f64, f64) {
        (dx * zoom + offx, dy * zoom + offy)
    };
    let cx = ab.x + ab.width / 2.0;
    let cy = ab.y + ab.height / 2.0;
    let positions: [(f64, f64); 8] = [
        (ab.x, ab.y),                          // nw
        (cx, ab.y),                            // n
        (ab.x + ab.width, ab.y),               // ne
        (ab.x + ab.width, cy),                 // e
        (ab.x + ab.width, ab.y + ab.height),   // se
        (cx, ab.y + ab.height),                // s
        (ab.x, ab.y + ab.height),              // sw
        (ab.x, cy),                            // w
    ];
    const HANDLE_SIZE: f64 = 8.0;
    let half = HANDLE_SIZE / 2.0;
    ctx.set_fill_style_str("white");
    ctx.set_stroke_style_str("rgb(0, 120, 255)");
    ctx.set_line_width(1.5);
    for (dx, dy) in positions {
        let (vx, vy) = to_vp(dx, dy);
        ctx.fill_rect(vx - half, vy - half, HANDLE_SIZE, HANDLE_SIZE);
        ctx.stroke_rect(vx - half, vy - half, HANDLE_SIZE, HANDLE_SIZE);
    }
}

/// Pure geometry for `artboard_outline_preview` (Row 529): compute the
/// in-flight document-space outline rectangles for move, resize, or duplicate
/// when `update_while_dragging` is OFF (the document itself is untouched during
/// live frames). Twin of Swift `artboardOutlinePreviewRects`.
pub(crate) fn artboard_outline_preview_rects(
    doc: &crate::document::document::Document,
    mode: &str,
    hit_id: &str,
    dup_source_id: &str,
    panel_selection: &[String],
    handle_pos: &str,
    doc_press: (f64, f64),
    doc_cursor: (f64, f64),
    shift_held: bool,
    alt_held: bool,
) -> Vec<(f64, f64, f64, f64)> {
    let (mut dx, mut dy) = (doc_cursor.0 - doc_press.0, doc_cursor.1 - doc_press.1);
    if shift_held {
        if dx.abs() > dy.abs() { dy = 0.0; } else { dx = 0.0; }
    }
    match mode {
        "moving" => {
            let ids: Vec<&str> = if panel_selection.is_empty() {
                if hit_id.is_empty() { Vec::new() } else { vec![hit_id] }
            } else {
                panel_selection.iter().map(String::as_str).collect()
            };
            doc.artboards
                .iter()
                .filter(|ab| ids.contains(&ab.id.as_str()))
                .map(|ab| (ab.x + dx, ab.y + dy, ab.width, ab.height))
                .collect()
        }
        "duplicating" => {
            let src = if !dup_source_id.is_empty() { dup_source_id } else { hit_id };
            doc.artboards
                .iter()
                .find(|ab| ab.id == src)
                .map(|ab| vec![(ab.x + dx, ab.y + dy, ab.width, ab.height)])
                .unwrap_or_default()
        }
        "resizing" => {
            doc.artboards
                .iter()
                .find(|ab| ab.id == hit_id)
                .map(|ab| {
                    vec![crate::interpreter::effects::artboard_resize_compute(
                        handle_pos,
                        ab.x, ab.y, ab.width, ab.height,
                        doc_cursor.0, doc_cursor.1,
                        shift_held, alt_held,
                    )]
                })
                .unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

/// Draw the outline-preview rectangle(s) for in-flight move / resize /
/// duplicate gestures when document.artboard_options.update_while_dragging
/// is false (Row 529, ARTBOARD_TOOL.md §Update while dragging).
fn draw_artboard_outline_preview(
    ctx: &mut OverlayCtx,
    render: &serde_json::Value,
    eval_ctx: &serde_json::Value,
    model: &crate::document::model::Model,
) {
    let eval_str = |key: &str| -> String {
        let expr = render.get(key).and_then(|v| v.as_str()).unwrap_or("");
        if expr.is_empty() { return String::new(); }
        match crate::interpreter::expr::eval(expr, eval_ctx) {
            crate::interpreter::expr_types::Value::Str(s) => s,
            _ => String::new(),
        }
    };
    let eval_bool_field = |key: &str| -> bool {
        let expr = render.get(key).and_then(|v| v.as_str()).unwrap_or("");
        if expr.is_empty() { return false; }
        crate::interpreter::expr::eval(expr, eval_ctx).to_bool()
    };
    let mode = eval_str("mode");
    let hit_id = eval_str("artboard_id");
    let handle_pos = eval_str("handle_pos");
    let shift_held = eval_bool_field("shift_held");
    let alt_held = eval_bool_field("alt_held");
    let press_x = eval_number_field(eval_ctx, render.get("press_x"));
    let press_y = eval_number_field(eval_ctx, render.get("press_y"));
    let cursor_x = eval_number_field(eval_ctx, render.get("cursor_x"));
    let cursor_y = eval_number_field(eval_ctx, render.get("cursor_y"));

    let dup_source_id = eval_ctx
        .get("tool")
        .and_then(|t| t.get("artboard"))
        .and_then(|a| a.get("duplicate_source_id"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let panel_sel: Vec<String> = eval_ctx
        .get("active_document")
        .and_then(|ad| ad.get("artboards_panel_selection_ids"))
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default();

    let zoom = model.zoom_level;
    let offx = model.view_offset_x;
    let offy = model.view_offset_y;
    let to_doc = |sx: f64, sy: f64| -> (f64, f64) {
        if zoom == 0.0 { (sx, sy) } else { ((sx - offx) / zoom, (sy - offy) / zoom) }
    };
    let rects = artboard_outline_preview_rects(
        model.document(),
        &mode,
        &hit_id,
        dup_source_id,
        &panel_sel,
        &handle_pos,
        to_doc(press_x, press_y),
        to_doc(cursor_x, cursor_y),
        shift_held,
        alt_held,
    );
    if rects.is_empty() { return; }

    ctx.set_stroke_style_str("rgb(0, 120, 255)");
    ctx.set_line_width(1.0);
    for (x, y, w, h) in rects {
        let vx = x * zoom + offx;
        let vy = y * zoom + offy;
        let vw = w * zoom;
        let vh = h * zoom;
        ctx.stroke_rect(vx, vy, vw, vh);
        if mode == "resizing" {
            // ARTBOARD_TOOL.md §Update while dragging: resize handles render
            // on the outline so the user has something to hold visually.
            const HANDLE_SIZE: f64 = 8.0;
            let half = HANDLE_SIZE / 2.0;
            let handles = [
                (vx, vy), (vx + vw / 2.0, vy), (vx + vw, vy), (vx + vw, vy + vh / 2.0),
                (vx + vw, vy + vh), (vx + vw / 2.0, vy + vh), (vx, vy + vh), (vx, vy + vh / 2.0),
            ];
            ctx.set_fill_style_str("#ffffff");
            for (hx, hy) in handles {
                ctx.fill_rect(hx - half, hy - half, HANDLE_SIZE, HANDLE_SIZE);
                ctx.stroke_rect(hx - half, hy - half, HANDLE_SIZE, HANDLE_SIZE);
            }
        }
    }
}

/// A run of screen points in the selection's blue on a white casing, so that it
/// reads on any fill.
fn draw_cased(ctx: &mut OverlayCtx, points: &[(f64, f64)], closed: bool, dash: &[f64]) {
    for (colour, width, dash) in [("white", 3.0, &[][..]), ("rgb(0, 120, 255)", 1.0, dash)] {
        ctx.set_stroke_style_str(colour);
        ctx.set_line_width(width);
        ctx.set_line_dash(dash);
        ctx.begin_path();
        for (i, (x, y)) in points.iter().enumerate() {
            if i == 0 { ctx.move_to(*x, *y) } else { ctx.line_to(*x, *y) }
        }
        if closed { ctx.close_path(); }
        ctx.stroke();
    }
    ctx.set_line_dash(&[]);
}

/// `gradient_handles` (GRADIENT_TOOL.md, *Overlay*): the line of a linear, or
/// a radial's oval and first half-axis, and a mark for each handle, at one size
/// whatever the zoom.
fn draw_gradient_handles(ctx: &mut OverlayCtx, eval_ctx: &serde_json::Value, model: &crate::document::model::Model) {
    use crate::algorithms::gradient_handles::Handle;
    let fill = eval_ctx.get("state").and_then(|s| s.get("fill_on_top")).and_then(|v| v.as_bool()).unwrap_or(true);
    let Some(shown) = crate::interpreter::gradient_tool::shown(model.document(), fill) else { return };
    let to_screen = |(x, y): (f64, f64)| (x * model.zoom_level + model.view_offset_x, y * model.zoom_level + model.view_offset_y);
    let at = |h: Handle| shown.at(h).map(to_screen);
    if shown.linear {
        if let (Some(a), Some(b)) = (at(Handle::Start), at(Handle::End)) { draw_cased(ctx, &[a, b], false, &[]); }
    } else {
        draw_cased(ctx, &shown.oval.iter().map(|p| to_screen(*p)).collect::<Vec<_>>(), true, &[4.0, 3.0]);
        for h in [Handle::First, Handle::Focus] {
            if let (Some(c), Some(p)) = (at(Handle::Center), at(h)) { draw_cased(ctx, &[c, p], false, &[]); }
        }
    }
    ctx.set_fill_style_str("white");
    ctx.set_stroke_style_str("rgb(0, 120, 255)");
    ctx.set_line_width(1.5);
    for (h, p) in &shown.places {
        let (x, y) = to_screen(*p);
        ctx.begin_path();
        match h {
            Handle::Start | Handle::Center => ctx.arc(x, y, 4.5, 0.0, std::f64::consts::TAU),
            Handle::Second => ctx.arc(x, y, 3.5, 0.0, std::f64::consts::TAU),
            Handle::End | Handle::First => {
                for (i, (dx, dy)) in [(-4.0, -4.0), (4.0, -4.0), (4.0, 4.0), (-4.0, 4.0)].into_iter().enumerate() {
                    if i == 0 { ctx.move_to(x + dx, y + dy) } else { ctx.line_to(x + dx, y + dy) }
                }
                ctx.close_path();
            }
            Handle::Focus => {
                for (i, (dx, dy)) in [(0.0, -5.5), (5.5, 0.0), (0.0, 5.5), (-5.5, 0.0)].into_iter().enumerate() {
                    if i == 0 { ctx.move_to(x + dx, y + dy) } else { ctx.line_to(x + dx, y + dy) }
                }
                ctx.close_path();
            }
        }
        ctx.fill();
        ctx.stroke();
    }
}

/// `selection_box` (specification/BOX.md): the box round the selection and its
/// squares, at one size whatever the zoom. `drawn` is how a drag has it lie, ten
/// numbers; without it the box is where the selection is.
fn draw_selection_box(ctx: &mut OverlayCtx, drawn: Option<&serde_json::Value>, model: &crate::document::model::Model) {
    use crate::algorithms::box_handles::HandleBox;
    let n: Vec<f64> = drawn.and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|v| v.as_f64()).collect()).unwrap_or_default();
    let shape = match n[..] {
        [a, b, c, d, e, f, x, y, w, h] => HandleBox { to_page: crate::geometry::element::Transform { a, b, c, d, e, f }, rect: (x, y, w, h) },
        _ => match crate::document::box_tool::boxed(model.document()) {
            Some(b) => b.shape,
            None => return,
        },
    };
    let screen = |(x, y): (f64, f64)| (x * model.zoom_level + model.view_offset_x, y * model.zoom_level + model.view_offset_y);
    let ring = |ctx: &mut OverlayCtx, points: [(f64, f64); 4]| {
        ctx.begin_path();
        for (i, (x, y)) in points.into_iter().enumerate() {
            if i == 0 { ctx.move_to(x, y) } else { ctx.line_to(x, y) }
        }
        ctx.close_path();
    };
    ctx.set_stroke_style_str("rgba(0, 120, 215, 0.9)");
    ctx.set_fill_style_str("white");
    ctx.set_line_width(1.0);
    let corners = shape.corners().map(screen);
    ring(ctx, corners);
    ctx.stroke();
    // The squares lie as the box does.
    let (u, v) = shape.directions();
    for (_, p) in shape.squares(model.zoom_level) {
        let (x, y) = screen(p);
        ring(ctx, [(-4.0, -4.0), (4.0, -4.0), (4.0, 4.0), (-4.0, 4.0)].map(|(i, j)| (x + u.0 * i + v.0 * j, y + u.1 * i + v.1 * j)));
        ctx.fill();
        ctx.stroke();
    }
}

fn draw_marquee_rect_overlay(
    ctx: &mut OverlayCtx,
    render: &serde_json::Value,
    eval_ctx: &serde_json::Value,
) {
    let x1 = eval_number_field(eval_ctx, render.get("x1"));
    let y1 = eval_number_field(eval_ctx, render.get("y1"));
    let x2 = eval_number_field(eval_ctx, render.get("x2"));
    let y2 = eval_number_field(eval_ctx, render.get("y2"));
    let x = x1.min(x2);
    let y = y1.min(y2);
    let w = (x1 - x2).abs();
    let h = (y1 - y2).abs();
    if w <= 0.0 || h <= 0.0 { return; }
    ctx.set_stroke_style_str("#666");
    ctx.set_line_width(1.0);
    let dash: [f64; 2] = [4.0, 2.0];
    ctx.set_line_dash(&dash);
    ctx.stroke_rect(x, y, w, h);
    // Reset dash so subsequent overlays draw solid.
    let empty: [f64; 0] = [];
    ctx.set_line_dash(&empty);
}

fn draw_rect_overlay(
    ctx: &mut OverlayCtx,
    render: &serde_json::Value,
    eval_ctx: &serde_json::Value,
) {
    let x = eval_number_field(eval_ctx, render.get("x"));
    let y = eval_number_field(eval_ctx, render.get("y"));
    let width = eval_number_field(eval_ctx, render.get("width"));
    let height = eval_number_field(eval_ctx, render.get("height"));
    // rx/ry give rounded corners — SVG-style. When either is > 0 the
    // fill/stroke path must walk corner arcs instead of using the
    // straight-corner fill_rect / stroke_rect fast path.
    let rx = eval_number_field(eval_ctx, render.get("rx"));
    let ry = eval_number_field(eval_ctx, render.get("ry"));
    let style_str = render
        .get("style")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let style = parse_style(style_str);

    let rounded = rx > 0.0 || ry > 0.0;
    // ⭐ ROW DU: this was a CLOSURE over `ctx`, which worked only because a
    // `CanvasRenderingContext2d` has interior mutability -- a `&self` handle
    // that mutates. `&mut OverlayCtx` does not, so a closure capturing it
    // cannot coexist with the `ctx.set_fill_style_str(..)` calls between its
    // uses. Inlined at both sites: two lines instead of a closure, and the
    // borrow is obvious rather than fought.

    if let Some(fill) = &style.fill {
        ctx.set_fill_style_str(fill);
        if rounded {
            build_rounded_rect_path(ctx, x, y, width, height, rx, ry);
            ctx.fill();
        } else {
            ctx.fill_rect(x, y, width, height);
        }
    }
    if let Some(stroke) = &style.stroke {
        ctx.set_stroke_style_str(stroke);
        if let Some(w) = style.stroke_width {
            ctx.set_line_width(w);
        }
        if let Some(dash) = &style.stroke_dasharray {
            let arr: Vec<f64> = dash.iter().copied().collect();
            ctx.set_line_dash(&arr);
        }
        if rounded {
            build_rounded_rect_path(ctx, x, y, width, height, rx, ry);
            ctx.stroke();
        } else {
            ctx.stroke_rect(x, y, width, height);
        }
        // Reset dash if we set one, so subsequent native strokes aren't
        // unexpectedly dashed. CanvasRenderingContext2d is stateful, so
        // reset with an empty array.
        if style.stroke_dasharray.is_some() {
            ctx.set_line_dash(&[]);
        }
    }
}

/// Draw an ellipse overlay. Fields: cx/cy/rx/ry (numbers or string
/// expressions), style (CSS subset — fill, stroke, stroke-width,
/// stroke-dasharray). Used by the ellipse drawing tool's drag preview
/// and any other tool that wants an SVG-style ellipse on the overlay
/// layer.
fn draw_ellipse_overlay(
    ctx: &mut OverlayCtx,
    render: &serde_json::Value,
    eval_ctx: &serde_json::Value,
) {
    let cx = eval_number_field(eval_ctx, render.get("cx"));
    let cy = eval_number_field(eval_ctx, render.get("cy"));
    let rx = eval_number_field(eval_ctx, render.get("rx"));
    let ry = eval_number_field(eval_ctx, render.get("ry"));
    if rx <= 0.0 || ry <= 0.0 {
        return;
    }
    let style_str = render
        .get("style")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let style = parse_style(style_str);

    // ⭐ ROW DU: inlined for the same reason as the rect arm above -- a closure
    // capturing `&mut OverlayCtx` cannot coexist with the style calls between
    // its uses. Canvas allowed it only through interior mutability.

    if let Some(fill) = &style.fill {
        ctx.set_fill_style_str(fill);
        ctx.begin_path();
        ctx.ellipse(cx, cy, rx, ry, 0.0, 0.0, std::f64::consts::TAU);
        ctx.fill();
    }
    if let Some(stroke) = &style.stroke {
        ctx.set_stroke_style_str(stroke);
        if let Some(w) = style.stroke_width {
            ctx.set_line_width(w);
        }
        if let Some(dash) = &style.stroke_dasharray {
            let arr: Vec<f64> = dash.iter().copied().collect();
            ctx.set_line_dash(&arr);
        }
        ctx.begin_path();
        ctx.ellipse(cx, cy, rx, ry, 0.0, 0.0, std::f64::consts::TAU);
        ctx.stroke();
        if style.stroke_dasharray.is_some() {
            ctx.set_line_dash(&[]);
        }
    }
}

/// Draw a straight-line overlay. Fields: x1/y1/x2/y2 (numbers or
/// string expressions), style (CSS subset). Stroke only — line
/// overlays don't have a fillable interior.
fn draw_line_overlay(
    ctx: &mut OverlayCtx,
    render: &serde_json::Value,
    eval_ctx: &serde_json::Value,
) {
    let x1 = eval_number_field(eval_ctx, render.get("x1"));
    let y1 = eval_number_field(eval_ctx, render.get("y1"));
    let x2 = eval_number_field(eval_ctx, render.get("x2"));
    let y2 = eval_number_field(eval_ctx, render.get("y2"));
    let style_str = render
        .get("style")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let style = parse_style(style_str);

    let Some(stroke) = &style.stroke else {
        return;
    };
    ctx.set_stroke_style_str(stroke);
    if let Some(w) = style.stroke_width {
        ctx.set_line_width(w);
    }
    if let Some(dash) = &style.stroke_dasharray {
        let arr: Vec<f64> = dash.iter().copied().collect();
        ctx.set_line_dash(&arr);
    }
    ctx.begin_path();
    ctx.move_to(x1, y1);
    ctx.line_to(x2, y2);
    ctx.stroke();
    if style.stroke_dasharray.is_some() {
        ctx.set_line_dash(&[]);
    }
}

/// Draw a closed polygon whose points come from a thread-local named
/// point buffer (see `interpreter::point_buffers`). Fields:
/// `buffer` (the buffer name), `style`. Used by Lasso's overlay.
fn draw_buffer_polygon_overlay(
    ctx: &mut OverlayCtx,
    render: &serde_json::Value,
    model: &Model,
) {
    let name = render
        .get("buffer")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if name.is_empty() {
        return;
    }
    // Buffer points are in document-space; map to viewport pixels
    // here because the overlay draws post-restore (identity transform).
    let z = model.zoom_level;
    let ox = model.view_offset_x;
    let oy = model.view_offset_y;
    let points: Vec<(f64, f64)> =
        crate::interpreter::point_buffers::with_points(name, |pts| {
            pts.iter().map(|p| (p.0 * z + ox, p.1 * z + oy)).collect()
        });
    draw_closed_polygon_from_points(ctx, &points, render);
}

/// Draw an OPEN polyline — like buffer_polygon but without
/// close_path / fill. Used by Pencil's overlay: the user sees the raw
/// traced path while dragging, then the final fit_curve result lands
/// as a Bezier Path element on mouseup.
///
/// Optional `close_hint` field (expression or bool) — when truthy,
/// additionally draws a 1 px dashed line from the last buffer point
/// back to the first, indicating that a close-at-release would fire
/// right now (Paintbrush §Overlay → Close-at-release hint).
fn draw_buffer_polyline_overlay(
    ctx: &mut OverlayCtx,
    render: &serde_json::Value,
    eval_ctx: &serde_json::Value,
    model: &Model,
) {
    let name = render
        .get("buffer")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if name.is_empty() {
        return;
    }
    // Buffer points are in document-space; map to viewport pixels
    // here because the overlay draws post-restore (identity transform).
    let z = model.zoom_level;
    let ox = model.view_offset_x;
    let oy = model.view_offset_y;
    let points: Vec<(f64, f64)> = crate::interpreter::point_buffers::with_points(
        name, |pts| pts.iter().map(|p| (p.0 * z + ox, p.1 * z + oy)).collect());
    if points.len() < 2 {
        return;
    }
    let style_str = render
        .get("style")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let style = parse_style(style_str);
    let Some(stroke) = &style.stroke else {
        return;
    };
    ctx.set_stroke_style_str(stroke);
    if let Some(w) = style.stroke_width {
        ctx.set_line_width(w);
    }
    if let Some(dash) = &style.stroke_dasharray {
        let arr: Vec<f64> = dash.iter().copied().collect();
        ctx.set_line_dash(&arr);
    }
    ctx.begin_path();
    ctx.move_to(points[0].0, points[0].1);
    for p in &points[1..] {
        ctx.line_to(p.0, p.1);
    }
    ctx.stroke();
    if style.stroke_dasharray.is_some() {
        ctx.set_line_dash(&[]);
    }

    // Close-at-release hint: dashed line from current cursor back to
    // press point when the `close_hint` field evaluates truthy.
    let hint_on = match render.get("close_hint") {
        None | Some(serde_json::Value::Null) => false,
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::String(s)) => {
            crate::interpreter::expr::eval(s, eval_ctx).to_bool()
        }
        _ => false,
    };
    if hint_on && points.len() >= 2 {
        let (sx, sy) = points[0];
        let (ex, ey) = *points.last().unwrap();
        ctx.set_stroke_style_str(stroke);
        ctx.set_line_width(1.0);
        let arr: [f64; 2] = [4.0, 4.0];
        ctx.set_line_dash(&arr);
        ctx.begin_path();
        ctx.move_to(ex, ey);
        ctx.line_to(sx, sy);
        ctx.stroke();
        ctx.set_line_dash(&[]);
    }
}

/// Draw the Partial Selection tool's overlay:
///   - Blue 3px handle circles + connecting lines for every Bezier
///     handle on every selected Path in the document (this is what
///     the user clicks on to drag a handle).
///   - Blue rubber-band rectangle when `mode == "marquee"`.
/// Draw the Blob Brush tool's oval cursor + drag preview.
///
/// The `oval_cursor` render type has two responsibilities per
/// BLOB_BRUSH_TOOL.md §Overlay:
///   1. Hover cursor — draws an oval outline at (x, y) using the
///      effective tip shape (size/angle/roundness). When `dashed`
///      is truthy, the stroke is dashed to signal erase mode.
///   2. Drag preview — when `mode != "idle"`, renders accumulated
///      dabs from the buffer as semi-transparent filled ovals (for
///      painting) or dashed outlines (for erasing).
///
/// Fields (all optional unless noted):
///   x, y              current pointer position (required)
///   default_size      tip diameter in pt (fallback when no active brush)
///   default_angle     tip rotation in degrees (fallback)
///   default_roundness tip aspect percent (fallback)
///   stroke_color      outline color (defaults black)
///   dashed            boolean; erase-mode visual
///   buffer            point buffer name (for drag preview)
///   mode              string tool mode (idle / painting / erasing)
fn draw_oval_cursor_overlay(
    ctx: &mut OverlayCtx,
    render: &serde_json::Value,
    eval_ctx: &serde_json::Value,
    model: &Model,
) {
    // Hover position + buffered dab points are document-space (Blob Brush
    // writes event.doc_x/doc_y); this overlay draws post-restore in screen
    // space, so map positions through the view transform and scale the tip
    // radius by zoom so the cursor oval matches the doc-space painted dab.
    let z = model.zoom_level;
    let ox = model.view_offset_x;
    let oy = model.view_offset_y;
    let cx = eval_number_field(eval_ctx, render.get("x")) * z + ox;
    let cy = eval_number_field(eval_ctx, render.get("y")) * z + oy;
    let size = eval_number_field(eval_ctx, render.get("default_size"))
        .max(1.0);
    let angle_deg = eval_number_field(eval_ctx, render.get("default_angle"));
    let roundness = eval_number_field(eval_ctx, render.get("default_roundness"))
        .max(1.0);
    let stroke_color = render.get("stroke_color")
        .and_then(|v| v.as_str())
        .unwrap_or("#000000")
        .to_string();
    let stroke_color = if stroke_color.is_empty() {
        "#000000".to_string()
    } else {
        stroke_color
    };
    // Expression fields may evaluate to a bool or a string literal.
    let eval_bool_render = |key: &str| -> bool {
        match render.get(key) {
            Some(serde_json::Value::Bool(b)) => *b,
            Some(serde_json::Value::String(s)) => {
                crate::interpreter::expr::eval(s, eval_ctx).to_bool()
            }
            _ => false,
        }
    };
    let dashed = eval_bool_render("dashed");
    let mode = render.get("mode")
        .and_then(|v| v.as_str())
        .map(|s| {
            // mode field may be an expression returning a string.
            if s.starts_with('\'') || s.starts_with('"') {
                s.trim_matches(|c: char| c == '\'' || c == '"').to_string()
            } else {
                match crate::interpreter::expr::eval(s, eval_ctx) {
                    crate::interpreter::expr_types::Value::Str(rs) => rs,
                    _ => s.to_string(),
                }
            }
        })
        .unwrap_or_else(|| "idle".to_string());

    let rx = size * 0.5 * z;
    let ry = size * (roundness / 100.0) * 0.5 * z;
    let rad = angle_deg.to_radians();

    // Drag preview: if a buffer is named and mode != idle, draw
    // each buffered point as an oval. Painting = semi-transparent
    // fill; erasing = dashed outline.
    if mode != "idle" {
        if let Some(buffer_name) = render.get("buffer").and_then(|v| v.as_str()) {
            let pts: Vec<(f64, f64)> =
                crate::interpreter::point_buffers::with_points(
                    buffer_name, |pts| {
                        pts.iter()
                            .map(|p| (p.0 * z + ox, p.1 * z + oy))
                            .collect()
                    });
            if pts.len() >= 2 {
                ctx.set_stroke_style_str(&stroke_color);
                ctx.set_fill_style_str(&stroke_color);
                ctx.set_line_width(1.0);
                let old_alpha = ctx.global_alpha();
                if mode == "painting" {
                    ctx.set_global_alpha(0.3);
                    for &(px, py) in &pts {
                        draw_oval_path(ctx, px, py, rx, ry, rad);
                        ctx.fill();
                    }
                    ctx.set_global_alpha(old_alpha);
                } else if mode == "erasing" {
                    let arr: [f64; 2] = [3.0, 3.0];
                    ctx.set_line_dash(&arr);
                    for &(px, py) in &pts {
                        draw_oval_path(ctx, px, py, rx, ry, rad);
                        ctx.stroke();
                    }
                    ctx.set_line_dash(&[]);
                }
            }
        }
    }

    // Hover cursor at (cx, cy). Stroke is dashed when Alt is held
    // (erase-mode signal).
    ctx.set_stroke_style_str(&stroke_color);
    ctx.set_line_width(1.0);
    if dashed {
        let arr: [f64; 2] = [4.0, 4.0];
        ctx.set_line_dash(&arr);
    }
    draw_oval_path(ctx, cx, cy, rx, ry, rad);
    ctx.stroke();
    if dashed {
        ctx.set_line_dash(&[]);
    }
    // 1 px screen-space crosshair for precision aiming.
    ctx.begin_path();
    ctx.move_to(cx - 3.0, cy);
    ctx.line_to(cx + 3.0, cy);
    ctx.move_to(cx, cy - 3.0);
    ctx.line_to(cx, cy + 3.0);
    ctx.stroke();
}

/// `cursor_color_chip` render type — a 12×12 px filled rectangle at
/// offset (+12, +12) from the cursor showing the cached
/// state.eyedropper_cache appearance. Visible only when the cache
/// is non-null and the eyedropper has seen the cursor at least once
/// (per the tool yaml's `if:` guard). See EYEDROPPER_TOOL.md
/// §Overlay.
///
/// Render fields:
///   x, y    cursor position (required, expression-evaluated).
///   cache   the cached Appearance JSON (expression yielding
///           state.eyedropper_cache; the renderer parses fill /
///           stroke from it).
fn draw_cursor_color_chip_overlay(
    ctx: &mut OverlayCtx,
    render: &serde_json::Value,
    eval_ctx: &serde_json::Value,
) {
    let cx = eval_number_field(eval_ctx, render.get("x"));
    let cy = eval_number_field(eval_ctx, render.get("y"));

    // Resolve `cache:` — accept either an inline object or an
    // expression string of the form `state.<key>` (since the expr
    // evaluator returns objects as JSON strings, we read the
    // underlying serde value out of eval_ctx directly).
    let cache_value: serde_json::Value = match render.get("cache") {
        Some(serde_json::Value::String(expr)) => {
            // Strip leading `state.` and look up the key in eval_ctx.
            let key = expr.trim().strip_prefix("state.").unwrap_or(expr);
            eval_ctx
                .get("state")
                .and_then(|s| s.get(key))
                .cloned()
                .unwrap_or(serde_json::Value::Null)
        }
        Some(v) => v.clone(),
        None => return,
    };
    if cache_value.is_null() {
        return;
    }

    // Geometry: 12×12 chip at (+12, +12) offset from the cursor.
    let chip_x = cx + 12.0;
    let chip_y = cy + 12.0;
    let chip_w = 12.0;
    let chip_h = 12.0;

    // Fill: cache.fill.color when present (solid). Otherwise render
    // the standard none-glyph (white background with a red diagonal).
    let fill_color = cache_value
        .get("fill")
        .and_then(|f| f.as_object())
        .and_then(|f| f.get("color"));

    if let Some(color_val) = fill_color {
        let css = color_value_to_css(color_val);
        ctx.set_fill_style_str(&css);
        ctx.fill_rect(chip_x, chip_y, chip_w, chip_h);
    } else {
        // None-glyph: white square with a red diagonal slash.
        ctx.set_fill_style_str("#ffffff");
        ctx.fill_rect(chip_x, chip_y, chip_w, chip_h);
        ctx.set_stroke_style_str("#ff0000");
        ctx.set_line_width(1.5);
        ctx.begin_path();
        ctx.move_to(chip_x, chip_y + chip_h);
        ctx.line_to(chip_x + chip_w, chip_y);
        ctx.stroke();
    }

    // Border: 1 px outline from cache.stroke.color when solid;
    // otherwise a fixed neutral outline so the chip stays visible
    // against any canvas backdrop.
    let stroke_color = cache_value
        .get("stroke")
        .and_then(|s| s.as_object())
        .and_then(|s| s.get("color"));
    let border_css = match stroke_color {
        Some(color_val) => color_value_to_css(color_val),
        None => "#888888".to_string(),
    };
    ctx.set_stroke_style_str(&border_css);
    ctx.set_line_width(1.0);
    ctx.stroke_rect(chip_x + 0.5, chip_y + 0.5, chip_w - 1.0, chip_h - 1.0);
}

/// Convert a serialized `Color` JSON value (RGB(a) tuple or hex
/// string) to a CSS color string usable by canvas2d. Falls back to
/// solid black on parse failure.
fn color_value_to_css(v: &serde_json::Value) -> String {
    if let Some(s) = v.as_str() {
        return s.to_string();
    }
    if let Some(arr) = v.as_array()
        && arr.len() >= 3
    {
        let r = (arr[0].as_f64().unwrap_or(0.0) * 255.0).round() as u8;
        let g = (arr[1].as_f64().unwrap_or(0.0) * 255.0).round() as u8;
        let b = (arr[2].as_f64().unwrap_or(0.0) * 255.0).round() as u8;
        return format!("rgb({},{},{})", r, g, b);
    }
    if let Some(obj) = v.as_object() {
        let r = obj.get("r").and_then(|x| x.as_f64()).unwrap_or(0.0);
        let g = obj.get("g").and_then(|x| x.as_f64()).unwrap_or(0.0);
        let b = obj.get("b").and_then(|x| x.as_f64()).unwrap_or(0.0);
        let r = (r * 255.0).round() as u8;
        let g = (g * 255.0).round() as u8;
        let b = (b * 255.0).round() as u8;
        return format!("rgb({},{},{})", r, g, b);
    }
    "#000000".to_string()
}

/// Build a rotated ellipse path at (cx, cy) and add it to the
/// current path; caller decides whether to fill or stroke.
fn draw_oval_path(
    ctx: &mut OverlayCtx,
    cx: f64, cy: f64, rx: f64, ry: f64, rad: f64,
) {
    const SEGMENTS: usize = 24;
    ctx.begin_path();
    for i in 0..=SEGMENTS {
        let t = 2.0 * std::f64::consts::PI * (i as f64) / (SEGMENTS as f64);
        let lx = rx * t.cos();
        let ly = ry * t.sin();
        let x = cx + lx * rad.cos() - ly * rad.sin();
        let y = cy + lx * rad.sin() + ly * rad.cos();
        if i == 0 {
            ctx.move_to(x, y);
        } else {
            ctx.line_to(x, y);
        }
    }
    ctx.close_path();
}

///
/// Fields:
///   mode: string — current tool mode
///   marquee_start_x/y, marquee_cur_x/y: marquee rect bounds
fn draw_partial_selection_overlay(
    ctx: &mut OverlayCtx,
    render: &serde_json::Value,
    eval_ctx: &serde_json::Value,
    model: &crate::document::model::Model,
) {
    use crate::geometry::element::{
        control_points, path_handle_positions, Element,
    };
    let sel_color = "rgb(0,120,255)";
    let doc = model.document();
    // Anchor + handle positions come back from control_points and
    // path_handle_positions in document coordinates. The overlay
    // context draws post-restore (identity transform), so map each
    // point through the active view transform: viewport_x = doc_x *
    // zoom + view_offset_x. Without this the handles render in raw
    // doc coords and land far off-screen whenever view_offset != 0.
    let zoom = model.zoom_level;
    let offx = model.view_offset_x;
    let offy = model.view_offset_y;
    for es in &doc.selection {
        // A selected transformed element stands for the path it holds.
        let path = crate::document::selection_geometry::drawn_path(doc, &es.path);
        if let Some(Element::Path(pe)) = doc.get_element(&path) {
            let frame = crate::document::evaluated_bounds::accumulated_transform(doc, &path, true).unwrap_or_default();
            let to_vp = |x: f64, y: f64| {
                let (x, y) = frame.apply_point(x, y);
                (x * zoom + offx, y * zoom + offy)
            };
            let anchors = control_points(&Element::Path(pe.clone()));
            for (ai, &(ax, ay)) in anchors.iter().enumerate() {
                let (h_in, h_out) = path_handle_positions(&pe.d, ai);
                for h in [h_in, h_out].iter().flatten() {
                    let (vax, vay) = to_vp(ax, ay);
                    let (vhx, vhy) = to_vp(h.0, h.1);
                    ctx.set_stroke_style_str(sel_color);
                    ctx.set_line_width(1.0);
                    ctx.begin_path();
                    ctx.move_to(vax, vay);
                    ctx.line_to(vhx, vhy);
                    ctx.stroke();

                    ctx.set_fill_style_str("white");
                    ctx.set_stroke_style_str(sel_color);
                    ctx.begin_path();
                    ctx.arc(vhx, vhy, 3.0, 0.0, std::f64::consts::TAU);
                    ctx.fill();
                    ctx.stroke();
                }
            }
        }
    }

    let mode = match render.get("mode") {
        Some(serde_json::Value::String(s)) => {
            match crate::interpreter::expr::eval(s, eval_ctx) {
                crate::interpreter::expr_types::Value::Str(v) => v,
                _ => String::new(),
            }
        }
        _ => String::new(),
    };
    if mode == "marquee" {
        let sx = eval_number_field(eval_ctx, render.get("marquee_start_x"));
        let sy = eval_number_field(eval_ctx, render.get("marquee_start_y"));
        let cx = eval_number_field(eval_ctx, render.get("marquee_cur_x"));
        let cy = eval_number_field(eval_ctx, render.get("marquee_cur_y"));
        let rx = sx.min(cx);
        let ry = sy.min(cy);
        let rw = (cx - sx).abs();
        let rh = (cy - sy).abs();
        ctx.set_stroke_style_str("rgba(0, 120, 215, 0.8)");
        ctx.set_fill_style_str("rgba(0, 120, 215, 0.1)");
        ctx.set_line_width(1.0);
        ctx.fill_rect(rx, ry, rw, rh);
        ctx.stroke_rect(rx, ry, rw, rh);
    }
}

/// The handles of the anchor that the Anchor Point tool holds
/// (`tool.anchor_point.hit_path`, `hit_anchor_idx`), where they are drawn: a
/// line from the anchor to each and a white circle, as the Partial Selection
/// tool has them.
fn draw_anchor_point_handles(ctx: &mut OverlayCtx, eval_ctx: &serde_json::Value, model: &Model) {
    use crate::geometry::element::{control_points, path_handle_positions, Element};
    let Some(state) = eval_ctx.pointer("/tool/anchor_point") else { return };
    let Some(path) = state.pointer("/hit_path/__path__").and_then(|v| v.as_array()).map(|a| {
        a.iter().filter_map(|n| n.as_u64()).map(|n| n as usize).collect::<Vec<usize>>()
    }) else { return };
    let index = state.get("hit_anchor_idx").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let doc = model.document();
    let Some(elem @ Element::Path(pe)) = doc.get_element(&path) else { return };
    let Some(&anchor) = control_points(elem).get(index) else { return };
    let frame = crate::document::evaluated_bounds::accumulated_transform(doc, &path, true);
    let on_screen = |p: (f64, f64)| {
        let (x, y) = frame.map_or(p, |t| t.apply_point(p.0, p.1));
        (x * model.zoom_level + model.view_offset_x, y * model.zoom_level + model.view_offset_y)
    };
    let (ax, ay) = on_screen(anchor);
    let (h_in, h_out) = path_handle_positions(&pe.d, index);
    ctx.set_stroke_style_str("rgb(0,120,255)");
    ctx.set_fill_style_str("white");
    ctx.set_line_width(1.0);
    for h in [h_in, h_out].into_iter().flatten() {
        let (hx, hy) = on_screen(h);
        ctx.begin_path();
        ctx.move_to(ax, ay);
        ctx.line_to(hx, hy);
        ctx.stroke();
        ctx.begin_path();
        ctx.arc(hx, hy, 3.0, 0.0, std::f64::consts::TAU);
        ctx.fill();
        ctx.stroke();
    }
}

/// Draw the Pen tool's in-progress overlay. Fields:
///   buffer: <anchor-buffer name>
///   mouse_x, mouse_y: current cursor (for the preview curve)
///   close_radius: px within which the cursor shows the close
///                 indicator (also decides the close-hit test)
///   take_radius: px within which a press takes hold of a handle or an
///                anchor: that mark gets a ring, and no preview curve
///   placing: bool — true when not currently dragging a handle,
///            which is when the preview curve is drawn
///
/// Mirrors the inlined overlay logic from the deleted PenTool::draw_overlay.
fn draw_pen_overlay(
    ctx: &mut OverlayCtx,
    render: &serde_json::Value,
    eval_ctx: &serde_json::Value,
    model: &Model,
) {
    let name = render
        .get("buffer")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if name.is_empty() {
        return;
    }
    // Anchors live in document-space (the buffer feeds add_path_from_anchor_buffer
    // directly); the overlay draws post-restore in viewport-pixel space, so each
    // coordinate has to go through the active view transform here.
    let z = model.zoom_level;
    let ox = model.view_offset_x;
    let oy = model.view_offset_y;
    let raw_anchors: Vec<crate::interpreter::anchor_buffers::Anchor> =
        crate::interpreter::anchor_buffers::with_anchors(name, |a| a.to_vec());
    if raw_anchors.is_empty() {
        return;
    }
    // Same shape as the buffered Anchor but in viewport pixels.
    let anchors: Vec<crate::interpreter::anchor_buffers::Anchor> = raw_anchors
        .iter()
        .map(|a| {
            let mut copy = a.clone();
            copy.x = a.x * z + ox;
            copy.y = a.y * z + oy;
            copy.hx_in = a.hx_in * z + ox;
            copy.hy_in = a.hy_in * z + oy;
            copy.hx_out = a.hx_out * z + ox;
            copy.hy_out = a.hy_out * z + oy;
            copy
        })
        .collect();
    // mouse_x / mouse_y in the YAML are now also doc-space (Pen
    // writes them from event.doc_x / event.doc_y), so convert here too.
    let mouse_x_doc = eval_number_field(eval_ctx, render.get("mouse_x"));
    let mouse_y_doc = eval_number_field(eval_ctx, render.get("mouse_y"));
    let mouse_x = mouse_x_doc * z + ox;
    let mouse_y = mouse_y_doc * z + oy;
    // close_radius stays in viewport pixels — the YAML supplies the
    // raw 8 here and we want it to feel constant on screen.
    let close_radius =
        eval_number_field(eval_ctx, render.get("close_radius")).max(1.0);
    let placing = match render.get("placing") {
        Some(serde_json::Value::String(s)) => {
            matches!(
                crate::interpreter::expr::eval(s, eval_ctx),
                crate::interpreter::expr_types::Value::Bool(true),
            )
        }
        Some(serde_json::Value::Bool(b)) => *b,
        _ => false,
    };
    let near_start = placing && anchors.len() >= 2
        && (mouse_x - anchors[0].x).hypot(mouse_y - anchors[0].y) <= close_radius;
    // What a press here would take hold of.
    let would_take = if placing && !near_start && z > 0.0 {
        crate::interpreter::anchor_buffers::hit(
            name, mouse_x_doc, mouse_y_doc, eval_number_field(eval_ctx, render.get("take_radius")) / z)
    } else {
        None
    };

    // Overlay styling read from the bundle spec (pen.yaml overlay.render),
    // same string-param pattern as the `buffer` read above. Defensive
    // fallbacks keep the prior hardcoded look if a key is missing.
    let path_color = render
        .get("path_color")
        .and_then(|v| v.as_str())
        .unwrap_or("black");
    let preview_color = render
        .get("preview_color")
        .and_then(|v| v.as_str())
        .unwrap_or("rgb(100,100,100)");
    let anchor_color = render
        .get("anchor_color")
        .and_then(|v| v.as_str())
        .unwrap_or("rgb(0,120,255)");
    let handle_color = render
        .get("handle_color")
        .and_then(|v| v.as_str())
        .unwrap_or("rgb(0,120,255)");
    let close_hit_color = render
        .get("close_hit_color")
        .and_then(|v| v.as_str())
        .unwrap_or("rgb(0,200,0)");
    let anchor_marker = render
        .get("anchor_marker")
        .and_then(|v| v.as_str())
        .unwrap_or("square");

    // 1. Committed curves between consecutive anchors.
    if anchors.len() >= 2 {
        ctx.set_stroke_style_str(path_color);
        ctx.set_line_width(1.0);
        ctx.begin_path();
        ctx.move_to(anchors[0].x, anchors[0].y);
        for i in 1..anchors.len() {
            let prev = &anchors[i - 1];
            let curr = &anchors[i];
            ctx.bezier_curve_to(
                prev.hx_out, prev.hy_out,
                curr.hx_in,  curr.hy_in,
                curr.x, curr.y,
            );
        }
        ctx.stroke();
    }

    // 2. Preview curve from last anchor to mouse. Only when we're
    //    not dragging the last anchor's handle — during drag, the
    //    live-updating last anchor's handles already show the shape.
    if placing && would_take.is_none() {
        let last = anchors.last().unwrap();
        let first = &anchors[0];

        ctx.set_stroke_style_str(preview_color);
        ctx.set_line_width(1.0);
        ctx.set_line_dash(&[4.0, 4.0]);

        ctx.begin_path();
        ctx.move_to(last.x, last.y);
        if near_start {
            ctx.bezier_curve_to(
                last.hx_out, last.hy_out,
                first.hx_in, first.hy_in,
                first.x, first.y,
            );
        } else {
            ctx.bezier_curve_to(
                last.hx_out, last.hy_out,
                mouse_x, mouse_y,
                mouse_x, mouse_y,
            );
        }
        ctx.stroke();
        ctx.set_line_dash(&[]);
    }

    // 3. Handle lines + 4. Anchor markers.
    let handle_r = 3.0;
    let anchor_half = 5.0; // HANDLE_DRAW_SIZE / 2
    let anchor_dot_r = 4.0; // filled-circle marker radius when anchor_marker == "dot"
    for a in &anchors {
        if a.smooth {
            ctx.set_stroke_style_str(handle_color);
            ctx.set_line_width(1.0);
            ctx.begin_path();
            ctx.move_to(a.hx_in, a.hy_in);
            ctx.line_to(a.hx_out, a.hy_out);
            ctx.stroke();

            ctx.set_fill_style_str("white");
            ctx.set_stroke_style_str(handle_color);
            ctx.begin_path();
            ctx.arc(
                a.hx_in, a.hy_in, handle_r,
                0.0, std::f64::consts::TAU,
            );
            ctx.fill();
            ctx.stroke();
            ctx.begin_path();
            ctx.arc(
                a.hx_out, a.hy_out, handle_r,
                0.0, std::f64::consts::TAU,
            );
            ctx.fill();
            ctx.stroke();
        }

        ctx.set_fill_style_str(anchor_color);
        ctx.set_stroke_style_str(anchor_color);
        if anchor_marker == "dot" {
            // Filled circle marker (canonical look).
            ctx.begin_path();
            ctx.arc(
                a.x, a.y, anchor_dot_r,
                0.0, std::f64::consts::TAU,
            );
            ctx.fill();
        } else {
            ctx.fill_rect(
                a.x - anchor_half, a.y - anchor_half,
                anchor_half * 2.0, anchor_half * 2.0,
            );
            ctx.stroke_rect(
                a.x - anchor_half, a.y - anchor_half,
                anchor_half * 2.0, anchor_half * 2.0,
            );
        }
    }

    // 5. Close indicator: ring around the first anchor when the cursor
    //    is within close_radius of it (close_hit_color from the spec).
    if near_start {
        let first = &anchors[0];
        ctx.set_stroke_style_str(close_hit_color);
        ctx.set_line_width(2.0);
        ctx.begin_path();
        ctx.arc(
            first.x, first.y, anchor_half + 2.0,
            0.0, std::f64::consts::TAU,
        );
        ctx.stroke();
    }
    // 6. The same ring, thinner and in the marks' own color, round what a
    //    press would take hold of.
    if let Some((i, part)) = would_take {
        use crate::interpreter::anchor_buffers::Part;
        let a = &anchors[i];
        let (x, y) = match part {
            Part::Anchor => (a.x, a.y),
            Part::In => (a.hx_in, a.hy_in),
            Part::Out => (a.hx_out, a.hy_out),
        };
        ctx.set_stroke_style_str(anchor_color);
        ctx.set_line_width(1.0);
        ctx.begin_path();
        ctx.arc(x, y, anchor_half + 2.0, 0.0, std::f64::consts::TAU);
        ctx.stroke();
    }
}

/// Draw a regular-N-gon overlay inscribed by a first-edge vector.
/// Fields: x1/y1/x2/y2 (the edge endpoints), sides (default 5),
/// style.
fn draw_regular_polygon_overlay(
    ctx: &mut OverlayCtx,
    render: &serde_json::Value,
    eval_ctx: &serde_json::Value,
) {
    let x1 = eval_number_field(eval_ctx, render.get("x1"));
    let y1 = eval_number_field(eval_ctx, render.get("y1"));
    let x2 = eval_number_field(eval_ctx, render.get("x2"));
    let y2 = eval_number_field(eval_ctx, render.get("y2"));
    let sides = eval_number_field(eval_ctx, render.get("sides")) as usize;
    let sides = if sides == 0 { 5 } else { sides };
    let pts = crate::geometry::regular_shapes::regular_polygon_points(
        x1, y1, x2, y2, sides,
    );
    draw_closed_polygon_from_points(ctx, &pts, render);
}

/// Draw a star overlay inscribed in a bounding box. Fields:
/// x1/y1/x2/y2 (box corners), points (default 5 outer vertices),
/// style.
fn draw_star_overlay(
    ctx: &mut OverlayCtx,
    render: &serde_json::Value,
    eval_ctx: &serde_json::Value,
) {
    let x1 = eval_number_field(eval_ctx, render.get("x1"));
    let y1 = eval_number_field(eval_ctx, render.get("y1"));
    let x2 = eval_number_field(eval_ctx, render.get("x2"));
    let y2 = eval_number_field(eval_ctx, render.get("y2"));
    let points_n = eval_number_field(eval_ctx, render.get("points")) as usize;
    let points_n = if points_n == 0 { 5 } else { points_n };
    let pts = crate::geometry::regular_shapes::star_points(
        x1, y1, x2, y2, points_n,
    );
    draw_closed_polygon_from_points(ctx, &pts, render);
}

/// Shared closed-polygon drawing: build a path from `points`, apply
/// fill/stroke style, and reset dash state if we set one. Shared by
/// the polygon and star overlay types — they differ only in how
/// points are computed.
fn draw_closed_polygon_from_points(
    ctx: &mut OverlayCtx,
    points: &[(f64, f64)],
    render: &serde_json::Value,
) {
    if points.is_empty() {
        return;
    }
    let style_str = render
        .get("style")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let style = parse_style(style_str);

    // ⭐ ROW DU: inlined -- a closure capturing `&mut OverlayCtx` cannot coexist
    // with the style calls between its uses (canvas allowed it only through
    // interior mutability). Written once as a helper so both arms share it.
    fn walk(ctx: &mut OverlayCtx, points: &[(f64, f64)]) {
        ctx.begin_path();
        ctx.move_to(points[0].0, points[0].1);
        for p in &points[1..] {
            ctx.line_to(p.0, p.1);
        }
        ctx.close_path();
    }

    if let Some(fill) = &style.fill {
        ctx.set_fill_style_str(fill);
        walk(ctx, points);
        ctx.fill();
    }
    if let Some(stroke) = &style.stroke {
        ctx.set_stroke_style_str(stroke);
        if let Some(w) = style.stroke_width {
            ctx.set_line_width(w);
        }
        if let Some(dash) = &style.stroke_dasharray {
            let arr: Vec<f64> = dash.iter().copied().collect();
            ctx.set_line_dash(&arr);
        }
        walk(ctx, points);
        ctx.stroke();
        if style.stroke_dasharray.is_some() {
            ctx.set_line_dash(&[]);
        }
    }
}

/// Begin + trace a rounded-rectangle path in the canvas context.
/// Matches native RoundedRectTool::draw_overlay: max-radius is clamped
/// to half the shorter side so the arcs don't overlap on small rects.
fn build_rounded_rect_path(
    ctx: &mut OverlayCtx,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    rx: f64,
    ry: f64,
) {
    // SVG allows distinct rx / ry; native only uses one radius. Use
    // the stronger constraint of both for overlap-safe clamping.
    let r = rx.max(ry).min(w / 2.0).min(h / 2.0).max(0.0);
    // Each corner a quarter of a circle, as the shape it previews is drawn (row 591).
    let k = r * crate::painter::element_render::ELLIPSE_KAPPA;
    ctx.begin_path();
    ctx.move_to(x + r, y);
    ctx.line_to(x + w - r, y);
    ctx.bezier_curve_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    ctx.line_to(x + w, y + h - r);
    ctx.bezier_curve_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    ctx.line_to(x + r, y + h);
    ctx.bezier_curve_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    ctx.line_to(x, y + r);
    ctx.bezier_curve_to(x, y + r - k, x + r - k, y, x + r, y);
    ctx.close_path();
}

/// The box the page shows for the selection, or `None` when nothing selected
/// resolves. The transform tools' pivot is its middle, so what is drawn and
/// what is applied read one box.
fn selected_box_on_page(model: &Model) -> Option<(f64, f64, f64, f64)> {
    let doc = model.document();
    doc.selection
        .iter()
        .any(|es| doc.get_element(&es.path).is_some())
        .then(|| crate::document::evaluated_bounds::selection_evaluated_bounds(doc))
}

/// Resolve the reference-point coordinate for a transform-tool
/// overlay. Reads the `ref_point` render field (a `Value::List` of
/// two numbers expressed as `state.transform_reference_point`) or,
/// when null, falls back to the selection's union bbox center.
/// Returns `None` when there is no selection — the caller skips
/// drawing in that case (matches SCALE_TOOL.md §Reference point §
/// Visibility).
fn resolve_overlay_reference_point(
    eval_ctx: &serde_json::Value,
    render: &serde_json::Value,
    model: &Model,
) -> Option<(f64, f64)> {
    use crate::interpreter::expr_types::Value;
    // Custom reference point (state.transform_reference_point), if set.
    if let Some(field) = render.get("ref_point") {
        if let Some(expr) = field.as_str() {
            if let Value::List(items) = crate::interpreter::expr::eval(expr, eval_ctx) {
                if items.len() >= 2 {
                    if let (Some(rx), Some(ry)) = (items[0].as_f64(), items[1].as_f64()) {
                        return Some((rx, ry));
                    }
                }
            }
        }
    }
    // Fallback: selection union bbox center.
    let (x, y, w, h) = selected_box_on_page(model)?;
    Some((x + w / 2.0, y + h / 2.0))
}

/// Draw the cyan-blue reference-point cross overlay used by Scale,
/// Rotate, and Shear. Per SCALE_TOOL.md §Reference-point cross
/// overlay: 12 px crosshair + 2 px center dot, color #4A9EFF.
/// Hidden when there is no selection.
fn draw_reference_point_cross(
    ctx: &mut OverlayCtx,
    render: &serde_json::Value,
    eval_ctx: &serde_json::Value,
    model: &Model,
) {
    let Some((doc_rx, doc_ry)) = resolve_overlay_reference_point(eval_ctx, render, model) else {
        return;
    };
    // The reference point is document-space (scale/rotate/shear store it in
    // doc coords); map it to screen for drawing. The crosshair is a fixed-size
    // screen widget — arms and dot stay in pixels, never scaled by zoom.
    let z = model.zoom_level;
    let rx = doc_rx * z + model.view_offset_x;
    let ry = doc_ry * z + model.view_offset_y;
    const COLOR: &str = "#4A9EFF";
    const ARM: f64 = 6.0; // half-length → 12 px crosshair
    const DOT: f64 = 2.0;

    ctx.set_stroke_style_str(COLOR);
    ctx.set_line_width(1.0);
    // Horizontal arm.
    ctx.begin_path();
    ctx.move_to(rx - ARM, ry);
    ctx.line_to(rx + ARM, ry);
    ctx.stroke();
    // Vertical arm.
    ctx.begin_path();
    ctx.move_to(rx, ry - ARM);
    ctx.line_to(rx, ry + ARM);
    ctx.stroke();
    // Center dot.
    ctx.set_fill_style_str(COLOR);
    ctx.begin_path();
    ctx.arc(rx, ry, DOT, 0.0, std::f64::consts::TAU);
    ctx.fill();
}

/// Draw the dashed post-transform bounding-box ghost during a drag.
/// Reads `transform_kind` ("scale" / "rotate" / "shear"), the press
/// and cursor coordinates, and the shift_held flag from the render
/// dict, then composes the matrix via algorithms::transform_apply
/// and draws the union bbox of the selection under that matrix.
fn draw_bbox_ghost(
    ctx: &mut OverlayCtx,
    render: &serde_json::Value,
    eval_ctx: &serde_json::Value,
    model: &Model,
) {
    use crate::algorithms::{align, transform_apply};
    use crate::geometry::element::Transform;

    let Some((rx, ry)) = resolve_overlay_reference_point(eval_ctx, render, model) else {
        return;
    };
    let kind = render.get("transform_kind")
        .and_then(|v| v.as_str())
        .map(|s| {
            // The yaml writes "'scale'" so the runtime treats it as a
            // string literal expression. Strip the wrapping quotes if
            // present.
            crate::interpreter::expr::eval(s, eval_ctx)
        })
        .map(|v| match v {
            crate::interpreter::expr_types::Value::Str(s) => s,
            _ => String::new(),
        })
        .unwrap_or_default();

    let px = eval_number_field(eval_ctx, render.get("press_x"));
    let py = eval_number_field(eval_ctx, render.get("press_y"));
    let cx = eval_number_field(eval_ctx, render.get("cursor_x"));
    let cy = eval_number_field(eval_ctx, render.get("cursor_y"));
    let shift = render.get("shift_held")
        .and_then(|v| v.as_str())
        .map(|s| crate::interpreter::expr::eval(s, eval_ctx).to_bool())
        .unwrap_or(false);

    // Build the matrix per the gesture's tool kind. Mirrors the
    // logic in interpreter::effects::doc.<tool>.apply but stays in
    // overlay-land — no document mutation.
    let matrix: Transform = match kind.as_str() {
        "scale" => {
            let denom_x = px - rx;
            let denom_y = py - ry;
            let sx = if denom_x.abs() < 1e-9 { 1.0 } else { (cx - rx) / denom_x };
            let sy = if denom_y.abs() < 1e-9 { 1.0 } else { (cy - ry) / denom_y };
            let (sx, sy) = if shift {
                let prod = sx * sy;
                let sign = if prod >= 0.0 { 1.0 } else { -1.0 };
                let mag = prod.abs().sqrt();
                let s = sign * mag;
                (s, s)
            } else { (sx, sy) };
            transform_apply::scale_matrix(sx, sy, rx, ry)
        }
        "rotate" => {
            // Counter-clockwise on screen, as `drag_to_rotate_angle` has it.
            let theta_press = (py - ry).atan2(px - rx);
            let theta_cursor = (cy - ry).atan2(cx - rx);
            let mut theta_deg = (theta_press - theta_cursor).to_degrees();
            if shift { theta_deg = (theta_deg / 45.0).round() * 45.0; }
            transform_apply::rotate_matrix(theta_deg, rx, ry)
        }
        "shear" => {
            let (angle, axis, axis_angle) =
                crate::interpreter::effects::drag_to_shear_params(px, py, cx, cy, rx, ry, shift);
            transform_apply::shear_matrix(angle, &axis, axis_angle, rx, ry)
        }
        _ => Transform::IDENTITY,
    };

    // Compute the selection's pre-transform union bbox in document space.
    let Some((bx, by, bw, bh)) = selected_box_on_page(model) else { return };

    // Transform the four corners in DOCUMENT space — the matrix, its pivot
    // (rx, ry), and the bbox are all doc-space — then map each corner to
    // screen for drawing. The dashed stroke pattern stays in screen pixels
    // (a fixed 4/2 dash, not scaled by zoom).
    let corners = [
        matrix.apply_point(bx,        by),
        matrix.apply_point(bx + bw,   by),
        matrix.apply_point(bx + bw,   by + bh),
        matrix.apply_point(bx,        by + bh),
    ];
    let z = model.zoom_level;
    let offx = model.view_offset_x;
    let offy = model.view_offset_y;
    let to_screen = |p: (f64, f64)| (p.0 * z + offx, p.1 * z + offy);

    ctx.set_stroke_style_str("#4A9EFF");
    ctx.set_line_width(1.0);
    let dash: [f64; 2] = [4.0, 2.0];
    ctx.set_line_dash(&dash);
    ctx.begin_path();
    let c0 = to_screen(corners[0]);
    ctx.move_to(c0.0, c0.1);
    for c in &corners[1..] {
        let s = to_screen(*c);
        ctx.line_to(s.0, s.1);
    }
    ctx.close_path();
    ctx.stroke();
    // Reset dash so subsequent native strokes aren't unexpectedly dashed.
    ctx.set_line_dash(&[]);
}

/// Pure cursor rule for YAML-driven tools (Row 528). Maps `(tool_id,
/// spec_cursor, tool_state)` to the canonical cursor token. Shared by
/// `YamlTool::cursor_css_override`, the Windows FFI export `jas_canvas_cursor`,
/// and pinned against `test_fixtures/cursor_states/cursor_states.json`.
/// Swift twin: `cursorForYamlToolState` in `JasSwift/Sources/Tools/YamlTool.swift`.
pub fn cursor_for_yaml_tool_state(
    tool_id: &str,
    spec_cursor: Option<&str>,
    tool_state: Option<&serde_json::Value>,
) -> Option<String> {
    let read_str = |k: &str| -> &str {
        tool_state
            .and_then(|s| s.get(k))
            .and_then(|v| v.as_str())
            .unwrap_or("")
    };
    let read_bool = |k: &str| -> bool {
        tool_state
            .and_then(|s| s.get(k))
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    };
    match tool_id {
        "hand" => {
            if read_str("mode") == "panning" {
                Some("grabbing".into())
            } else {
                spec_cursor.map(String::from)
            }
        }
        "zoom" => {
            if read_bool("alt_held") {
                Some("zoom-out".into())
            } else {
                spec_cursor.map(String::from)
            }
        }
        "artboard" => {
            let resize_cursor_for = |pos: &str| -> &'static str {
                match pos {
                    "nw" | "se" => "nwse-resize",
                    "ne" | "sw" => "nesw-resize",
                    "n" | "s" => "ns-resize",
                    "e" | "w" => "ew-resize",
                    _ => "default",
                }
            };
            match read_str("mode") {
                "moving" | "moving_pending" => return Some("move".into()),
                "duplicating" | "duplicating_pending" => return Some("copy".into()),
                "resizing" => return Some(resize_cursor_for(read_str("hit_handle_pos")).into()),
                "creating" => return Some("crosshair".into()),
                _ => {}
            }
            let hover = read_str("hover_kind");
            if let Some(rest) = hover.strip_prefix("handle:") {
                return Some(resize_cursor_for(rest).into());
            }
            match hover {
                "interior" => Some(if read_bool("alt_held") { "copy" } else { "move" }.into()),
                "empty" => Some("crosshair".into()),
                _ => spec_cursor.map(String::from),
            }
        }
        "gradient" => match (read_str("handle"), read_str("mode")) {
            ("", _) => spec_cursor.map(String::from),
            (_, "handle") => Some("grabbing".into()),
            _ => Some("grab".into()),
        },
        // The box with handles: the pointer that its probe has told.
        "selection" => match read_str("box_cursor") {
            "" => spec_cursor.map(String::from),
            over => Some(over.into()),
        },
        _ => spec_cursor.map(String::from),
    }
}

/// Every canonical cursor token in `test_fixtures/cursor_states/cursor_states.json`.
const CANONICAL_CURSOR_TOKENS: &[&str] = &[
    "arrow",
    "default",
    "hollow_arrow",
    "hollow_arrow_plus",
    "crosshair",
    "eyedropper",
    "open_hand",
    "grab",
    "grabbing",
    "zoom_in",
    "zoom-in",
    "zoom_out",
    "zoom-out",
    "move",
    "copy",
    "nwse-resize",
    "nesw-resize",
    "ns-resize",
    "ew-resize",
    "rotate",
    "text",
    "none",
];

/// Normalize any tool's `cursor_css_override()` into a `&'static str` canonical
/// cursor token from `test_fixtures/cursor_states/cursor_states.json`. Used by
/// the Windows FFI export `jas_canvas_cursor` so no allocation crosses the ABI
/// and inline web SVG `url(...)` strings never reach native shells.
pub fn canonical_cursor_token(tool_id: &str, override_css: Option<&str>) -> &'static str {
    if let Some(raw) = override_css {
        if raw == "ibeam" {
            return "text";
        }
        if let Some(&tok) = CANONICAL_CURSOR_TOKENS.iter().find(|&&t| t == raw) {
            return tok;
        }
        if raw.starts_with("url(") && raw.ends_with(", text") {
            return "text";
        }
        if raw.starts_with("url(") && raw.ends_with(", crosshair") {
            return "crosshair";
        }
        return "default";
    }
    match tool_id {
        "type" | "type_on_path" => "text",
        "selection" => "arrow",
        "partial_selection" => "hollow_arrow",
        "interior_selection" => "hollow_arrow_plus",
        "hand" => "open_hand",
        "zoom" => "zoom_in",
        "eyedropper" => "eyedropper",
        "blob_brush" => "none",
        _ => "crosshair",
    }
}

/// CSS `cursor` value for the Partial Selection tool. Inline SVG with a 2-color
/// (white fill / black stroke) arrow shape; hotspot at the tip near (1, 1).
const HOLLOW_ARROW_CSS: &str = "url(\"data:image/svg+xml;utf8,\
    <svg xmlns='http://www.w3.org/2000/svg' width='20' height='20' viewBox='0 0 20 20'>\
    <path d='M1.5,1.5 L1.5,15 L5,11.5 L7.5,17 L10,16 L7.5,11 L13,11 Z' \
    fill='white' stroke='black' stroke-width='1.5' stroke-linejoin='miter'/>\
    </svg>\") 1 1, default";

/// CSS `cursor` value for Interior Selection. Same hollow arrow as
/// `HOLLOW_ARROW_CSS` plus a "+" badge at the upper-right (around 13, 4)
/// signalling group-drill-in. Hotspot still at the arrow tip (1, 1).
const HOLLOW_ARROW_PLUS_CSS: &str = "url(\"data:image/svg+xml;utf8,\
    <svg xmlns='http://www.w3.org/2000/svg' width='22' height='22' viewBox='0 0 22 22'>\
    <path d='M1.5,1.5 L1.5,15 L5,11.5 L7.5,17 L10,16 L7.5,11 L13,11 Z' \
    fill='white' stroke='black' stroke-width='1.5' stroke-linejoin='miter'/>\
    <path d='M13,2 L13,8 M10,5 L16,5' stroke='black' stroke-width='1.5' stroke-linecap='square'/>\
    </svg>\") 1 1, default";

/// CSS `cursor` value beside a corner of the box with handles, where a drag
/// turns: a bent arrow with a head at each end, black on white, its middle the
/// hotspot.
const ROTATE_CSS: &str = "url(\"data:image/svg+xml;utf8,\
    <svg xmlns='http://www.w3.org/2000/svg' width='22' height='22' viewBox='0 0 22 22' stroke-linecap='round'>\
    <path d='M4,15 A7.5,7.5 0 1 1 18,15 M1.5,11.5 L4,15.5 L7.5,12.5 M14.5,12.5 L18,15.5 L20.5,11.5' \
    fill='none' stroke='white' stroke-width='4'/>\
    <path d='M4,15 A7.5,7.5 0 1 1 18,15 M1.5,11.5 L4,15.5 L7.5,12.5 M14.5,12.5 L18,15.5 L20.5,11.5' \
    fill='none' stroke='black' stroke-width='1.6'/>\
    </svg>\") 11 11, default";

/// Translate a canonical/yaml cursor name into a value the browser recognizes
/// as a CSS `cursor` keyword. Shared by the web canvas (`workspace/app.rs`) and
/// pinned against `test_fixtures/cursor_states/cursor_states.json`.
pub fn yaml_cursor_to_css(name: &str) -> &str {
    match name {
        "open_hand" => "grab",
        "arrow" => "default",
        "zoom_in" => "zoom-in",
        "zoom_out" => "zoom-out",
        "eyedropper" => "crosshair",
        "ibeam" => "text",
        "hollow_arrow" => HOLLOW_ARROW_CSS,
        "hollow_arrow_plus" => HOLLOW_ARROW_PLUS_CSS,
        "rotate" => ROTATE_CSS,
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_spec() -> serde_json::Value {
        serde_json::json!({
            "id": "selection",
            "cursor": "arrow",
            "menu_label": "Selection Tool",
            "shortcut": "V",
            "state": {
                "mode": { "default": "idle", "enum": ["idle", "marquee"] },
                "marquee_start_x": { "default": 0 }
            },
            "handlers": {
                "on_enter": [
                    { "set": { "tool.selection.mode": "'idle'" } }
                ],
                "on_mousedown": [
                    { "set": { "tool.selection.marquee_start_x": "event.x" } }
                ]
            },
            "overlay": {
                "if": "tool.selection.mode == 'marquee'",
                "render": {
                    "type": "rect",
                    "x": "tool.selection.marquee_start_x",
                    "style": "stroke: #4a90d9;"
                }
            }
        })
    }

    /// The arrow keys are the polygon's and the star's only while one is drawn;
    /// else they nudge the selection. Swift's
    /// `theArrowsAreTakenOnlyWhileAPolygonIsDrawn`.
    #[test]
    fn the_arrows_are_taken_only_while_a_polygon_is_drawn() {
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        for id in ["polygon", "star"] {
            let mut tool = YamlTool::from_workspace_tool(&ws.data()["tools"][id]).unwrap();
            let mut model = Model::default();
            assert!(!tool.claims_key("ArrowUp"), "{id}: idle");
            tool.on_press(&mut model, 10.0, 10.0, false, false);
            assert!(tool.claims_key("ArrowUp") && tool.claims_key("ArrowDown"), "{id}");
            assert!(!tool.claims_key("ArrowLeft"), "{id}");
            tool.on_release(&mut model, 60.0, 60.0, false, false);
            assert!(!tool.claims_key("ArrowUp"), "{id}: drawn");
        }
    }

    #[test]
    fn parses_all_top_level_fields() {
        let spec = ToolSpec::from_workspace_tool(&minimal_spec()).unwrap();
        assert_eq!(spec.id, "selection");
        assert_eq!(spec.cursor.as_deref(), Some("arrow"));
        assert_eq!(spec.menu_label.as_deref(), Some("Selection Tool"));
        assert_eq!(spec.shortcut.as_deref(), Some("V"));
    }

    #[test]
    fn parses_state_defaults_from_long_form() {
        let spec = ToolSpec::from_workspace_tool(&minimal_spec()).unwrap();
        assert_eq!(
            spec.state_defaults.get("mode"),
            Some(&serde_json::json!("idle")),
        );
        assert_eq!(
            spec.state_defaults.get("marquee_start_x"),
            Some(&serde_json::json!(0)),
        );
    }

    #[test]
    fn parses_state_defaults_from_shorthand() {
        // shorthand: `<key>: <scalar>`
        let raw = serde_json::json!({
            "id": "t",
            "state": { "x": 42, "s": "hello" }
        });
        let spec = ToolSpec::from_workspace_tool(&raw).unwrap();
        assert_eq!(spec.state_defaults.get("x"), Some(&serde_json::json!(42)));
        assert_eq!(
            spec.state_defaults.get("s"),
            Some(&serde_json::json!("hello")),
        );
    }

    #[test]
    fn missing_default_in_long_form_becomes_null() {
        let raw = serde_json::json!({
            "id": "t",
            "state": { "x": { "enum": ["a", "b"] } }
        });
        let spec = ToolSpec::from_workspace_tool(&raw).unwrap();
        assert_eq!(
            spec.state_defaults.get("x"),
            Some(&serde_json::Value::Null),
        );
    }

    #[test]
    fn parses_handlers_into_effect_lists() {
        let spec = ToolSpec::from_workspace_tool(&minimal_spec()).unwrap();
        let enter = spec.handler("on_enter");
        assert_eq!(enter.len(), 1);
        assert!(enter[0].get("set").is_some());
        let down = spec.handler("on_mousedown");
        assert_eq!(down.len(), 1);
    }

    #[test]
    fn handler_returns_empty_slice_for_unknown_event() {
        let spec = ToolSpec::from_workspace_tool(&minimal_spec()).unwrap();
        assert_eq!(spec.handler("on_keydown"), &[] as &[serde_json::Value]);
    }

    #[test]
    fn parses_overlay_spec() {
        let spec = ToolSpec::from_workspace_tool(&minimal_spec()).unwrap();
        assert_eq!(spec.overlay.len(), 1, "overlay should be present");
        let overlay = &spec.overlay[0];
        assert_eq!(
            overlay.guard.as_deref(),
            Some("tool.selection.mode == 'marquee'"),
        );
        assert_eq!(overlay.render["type"], serde_json::json!("rect"));
    }

    #[test]
    fn parses_overlay_list_form() {
        // Transform-tool family uses a list of {if, render} entries.
        let raw = serde_json::json!({
            "id": "scale",
            "handlers": {},
            "overlay": [
                { "if": "true", "render": { "type": "reference_point_cross" } },
                { "if": "tool.scale.mode == 'scaling'", "render": { "type": "bbox_ghost" } },
            ],
        });
        let spec = ToolSpec::from_workspace_tool(&raw).unwrap();
        assert_eq!(spec.overlay.len(), 2);
        assert_eq!(spec.overlay[0].render["type"], "reference_point_cross");
        assert_eq!(spec.overlay[1].render["type"], "bbox_ghost");
    }

    #[test]
    fn missing_overlay_becomes_empty() {
        let raw = serde_json::json!({ "id": "no_overlay" });
        let spec = ToolSpec::from_workspace_tool(&raw).unwrap();
        assert!(spec.overlay.is_empty());
    }

    #[test]
    fn missing_id_returns_none() {
        let raw = serde_json::json!({ "cursor": "arrow" });
        assert!(ToolSpec::from_workspace_tool(&raw).is_none());
    }

    #[test]
    fn empty_state_and_handlers_are_ok() {
        let raw = serde_json::json!({ "id": "t" });
        let spec = ToolSpec::from_workspace_tool(&raw).unwrap();
        assert!(spec.state_defaults.is_empty());
        assert!(spec.handlers.is_empty());
        assert!(spec.overlay.is_empty());
    }

    #[test]
    fn overlay_without_render_is_rejected() {
        let raw = serde_json::json!({
            "id": "t",
            "overlay": { "if": "true" }
        });
        let spec = ToolSpec::from_workspace_tool(&raw).unwrap();
        assert!(spec.overlay.is_empty());
    }

    // ── YamlTool dispatch tests (Phase 3c) ─────────────────────────

    use crate::document::controller::Controller;
    use crate::document::document::Document;
    use crate::document::model::Model;
    use crate::geometry::element::{
        Color, CommonProps, Element, Fill, LayerElem, RectElem,
    };

    /// The cross is drawn at the pivot the tool will use: the middle of the
    /// shape as drawn. The stored box's middle is (60, 105).
    #[test]
    fn the_default_centre_cross_sits_on_a_turned_shape() {
        use crate::document::document::ElementSelection;
        let mut model = model_with_rect_at(30.0, 90.0, 60.0, 30.0);
        let mut doc = model.document().clone();
        doc.get_element_mut(&vec![0, 0]).unwrap().common_mut().transform =
            Some(crate::geometry::element::Transform { a: 0.0, b: 1.0, c: -1.0, d: 0.0, e: 225.0, f: 45.0 });
        doc.selection = vec![ElementSelection::all(vec![0, 0])];
        model.edit_document(doc);
        let at = |m: &Model| resolve_overlay_reference_point(
            &serde_json::json!({}), &serde_json::json!({}), m);
        assert_eq!(at(&model), Some((120.0, 105.0)));
        let mut none = model.document().clone();
        none.selection.clear();
        model.edit_document(none);
        assert_eq!(at(&model), None, "nothing selected: no cross");
    }

    fn model_with_rect_at(x: f64, y: f64, w: f64, h: f64) -> Model {
        let rect = Element::Rect(RectElem {
            x, y, width: w, height: h,
            rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)),
            stroke: None,
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(rect)],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        Model::new(
            Document {
                layers: vec![layer],
                selected_layer: 0,
                selection: Vec::new(),
                ..Document::default()
            },
            None,
        )
    }

    fn spec_with_mousedown_set() -> serde_json::Value {
        // Simplest tool: on_mousedown writes event.x to tool state.
        serde_json::json!({
            "id": "probe",
            "state": { "last_x": { "default": 0 } },
            "handlers": {
                "on_mousedown": [
                    { "set": { "tool.probe.last_x": "event.x" } }
                ]
            }
        })
    }

    fn tool_of(id: &str) -> YamlTool {
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        YamlTool::from_workspace_tool(&ws.data()["tools"][id]).unwrap()
    }

    /// Shift or Alt while the pointer rests: the last move comes again, with
    /// the button as it was, once for each change of the keys.
    #[test]
    fn a_tool_that_follows_the_keys_gets_its_last_move_again() {
        let mut tool = tool_of("line");
        let mut model = Model::default();
        tool.activate(&mut model);
        assert_eq!(tool.move_to_repeat(true, false, None), None, "no pointer yet");
        tool.on_move(&mut model, 5.0, 6.0, false, false, false);
        assert_eq!(tool.move_to_repeat(true, false, None), Some((5.0, 6.0, false)));
        assert_eq!(tool.move_to_repeat(false, false, None), None, "the same keys");
        tool.on_press(&mut model, 10.0, 20.0, false, false);
        tool.on_move(&mut model, 110.0, 50.0, false, false, true);
        assert_eq!(tool.move_to_repeat(false, true, None), Some((110.0, 50.0, true)));
        tool.on_move(&mut model, 110.0, 50.0, true, false, true);
        assert_eq!(tool.move_to_repeat(true, false, None), None, "a held key says itself again");
        assert_eq!(tool.move_to_repeat(false, false, None), Some((110.0, 50.0, true)), "Shift let go");
        tool.on_release(&mut model, 110.0, 50.0, true, false);
        assert_eq!(tool.move_to_repeat(false, false, None), Some((110.0, 50.0, false)), "the button is up");
        tool.activate(&mut model);
        assert_eq!(tool.move_to_repeat(true, false, None), None, "taken anew");
        // The Pencil does not ask for it.
        let mut other = tool_of("pencil");
        other.on_move(&mut model, 5.0, 6.0, false, false, false);
        assert_eq!(other.move_to_repeat(true, true, None), None);
    }

    /// A drawing of two rects, the left edges at 100 and at 300, and snapping on.
    fn two_rects() -> Model {
        let mut model = Model::default();
        for (x, y) in [(100.0, 100.0), (300.0, 300.0)] {
            Controller::add_element(&mut model, crate::geometry::element::Element::Rect(crate::geometry::element::RectElem {
                x, y, width: 40.0, height: 30.0, rx: 0.0, ry: 0.0,
                fill: Some(crate::geometry::element::Fill::new(crate::geometry::element::Color::BLACK)), stroke: None,
                common: Default::default(), fill_gradient: None, stroke_gradient: None,
            }));
        }
        Controller::set_selection(&mut model, vec![]);
        model.snapping = Some(crate::document::snap::Snapping { reach: 8.0, painted: false });
        model
    }

    fn left(model: &Model) -> f64 {
        let Some(crate::geometry::element::Element::Rect(r)) = model.document().get_element(&vec![0, 1]) else { panic!("the rect") };
        r.x
    }

    /// The pink line stands while the button is held and something is caught.
    #[test]
    fn what_was_caught_is_shown_only_while_the_button_is_held() {
        let (mut tool, mut model) = (tool_of("selection"), two_rects());
        tool.activate(&mut model);
        tool.on_press(&mut model, 320.0, 315.0, false, false);
        assert!(tool.snap.shown().is_empty());
        tool.on_move(&mut model, 200.0, 515.0, false, false, true);
        assert!(tool.snap.shown().is_empty(), "nothing is near");
        tool.on_move(&mut model, 123.0, 515.0, false, false, true);
        assert_eq!((left(&model), tool.snap.shown().len()), (100.0, 3), "both edges and the middle");
        tool.on_release(&mut model, 123.0, 515.0, false, false);
        assert_eq!((left(&model), tool.snap.shown().len()), (100.0, 0));
        // The Pen looks for its next point with the button up: caught, not shown.
        let mut pen = tool_of("pen");
        pen.activate(&mut model);
        pen.on_move(&mut model, 103.0, 98.0, false, false, false);
        assert_eq!(pen.tool_state("mouse_x").as_f64(), Some(100.0));
        assert!(pen.snap.shown().is_empty());
        pen.on_press(&mut model, 103.0, 98.0, false, false);
        assert!(!pen.snap.shown().is_empty());
    }

    /// The Pen takes hold of its anchor again with a press that was caught on it
    /// from further away than 8 pixels: the anchor does not jump. And it catches
    /// on a shape that is selected, which stays where it is.
    #[test]
    fn an_anchor_that_the_pen_holds_again_catches() {
        let (mut pen, mut model) = (tool_of("pen"), two_rects());
        model.snapping = Some(crate::document::snap::Snapping { reach: 20.0, painted: false });
        Controller::set_selection(&mut model, vec![crate::document::document::ElementSelection::all(vec![0, 0])]);
        let anchors = || crate::interpreter::anchor_buffers::with_anchors("pen", |a| a.iter().map(|a| (a.x, a.y)).collect::<Vec<_>>());
        pen.activate(&mut model);
        pen.on_press(&mut model, 103.0, 440.0, false, false);
        pen.on_release(&mut model, 103.0, 440.0, false, false);
        assert_eq!(anchors(), [(100.0, 440.0)]);
        pen.on_press(&mut model, 109.0, 440.0, false, false);
        pen.on_move(&mut model, 209.0, 490.0, false, false, true);
        assert_eq!(anchors(), [(200.0, 490.0)], "by as much as the hand");
        pen.on_move(&mut model, 154.0, 490.0, false, false, true);
        assert_eq!(anchors(), [(140.0, 490.0)], "the right edge of the selected rect");
        assert!(!pen.snap.shown().is_empty());
    }

    /// Its key is followed in the middle of a drag, in both directions.
    #[test]
    fn the_key_that_lets_go_runs_the_last_move_again() {
        let (mut tool, mut model) = (tool_of("rect"), two_rects());
        let on = model.snapping;
        tool.activate(&mut model);
        tool.on_press(&mut model, 103.0, 200.0, false, false);
        tool.on_move(&mut model, 137.0, 240.0, false, false, true);
        assert_eq!(tool.move_to_repeat(false, false, on), None, "as it was");
        assert_eq!(tool.move_to_repeat(false, false, None), Some((137.0, 240.0, true)));
        model.snapping = None;
        tool.on_move(&mut model, 137.0, 240.0, false, false, true);
        assert_eq!(tool.move_to_repeat(false, false, on), Some((137.0, 240.0, true)));
        // A tool that lets nothing catch does not ask for it.
        let mut other = tool_of("lasso");
        other.on_move(&mut model, 5.0, 6.0, false, false, false);
        assert_eq!(other.move_to_repeat(false, false, on), None);
    }

    /// Every drag looks around anew: a second one of the same shape catches on
    /// things where they are now. And Escape takes the pink lines away.
    #[test]
    fn the_second_drag_looks_around_anew() {
        let (mut tool, mut model) = (tool_of("selection"), two_rects());
        tool.activate(&mut model);
        tool.on_press(&mut model, 320.0, 315.0, false, false);
        tool.on_move(&mut model, 123.0, 515.0, false, false, true);
        tool.on_release(&mut model, 123.0, 515.0, false, false);
        assert_eq!(left(&model), 100.0);
        Controller::set_selection(&mut model, vec![crate::document::document::ElementSelection::all(vec![0, 0])]);
        crate::document::op_apply::op_apply(&mut model, &serde_json::json!({"op": "move_selection", "dx": 50.0, "dy": 0.0}));
        tool.on_press(&mut model, 120.0, 515.0, false, false);
        tool.on_move(&mut model, 173.0, 415.0, false, false, true);
        assert_eq!(left(&model), 150.0);
        assert!(!tool.snap.shown().is_empty());
        tool.on_key_event(&mut model, "Escape", KeyMods::default());
        assert!(tool.snap.shown().is_empty());
        assert_eq!(left(&model), 100.0);
    }

    /// An arrow key in the middle of a drag moves the shape too; what the drag
    /// measured against is gone, and nothing more is caught until the release.
    #[test]
    fn something_else_that_moves_the_shape_ends_the_catching() {
        let (mut tool, mut model) = (tool_of("selection"), two_rects());
        tool.activate(&mut model);
        tool.on_press(&mut model, 320.0, 315.0, false, false);
        tool.on_move(&mut model, 300.0, 415.0, false, false, true);
        crate::document::op_apply::op_apply(&mut model, &serde_json::json!({"op": "move_selection", "dx": 1.0, "dy": 0.0}));
        tool.on_move(&mut model, 123.0, 415.0, false, false, true);
        assert!(tool.snap.shown().is_empty());
        assert_ne!(left(&model), 100.0);
    }

    #[test]
    fn new_seeds_tool_state_from_defaults() {
        let spec = ToolSpec::from_workspace_tool(&spec_with_mousedown_set()).unwrap();
        let tool = YamlTool::new(spec);
        assert_eq!(tool.tool_state("last_x"), &serde_json::json!(0));
    }

    #[test]
    fn on_press_writes_tool_state_from_event_scope() {
        let spec = ToolSpec::from_workspace_tool(&spec_with_mousedown_set()).unwrap();
        let mut tool = YamlTool::new(spec);
        let mut model = Model::default();
        tool.on_press(&mut model, 17.0, 42.0, false, false);
        assert_eq!(tool.tool_state("last_x"), &serde_json::json!(17));
    }

    #[test]
    fn on_press_with_no_handler_is_noop() {
        // Spec declares no on_mousedown handler.
        let raw = serde_json::json!({
            "id": "empty",
            "state": { "x": { "default": 0 } }
        });
        let spec = ToolSpec::from_workspace_tool(&raw).unwrap();
        let mut tool = YamlTool::new(spec);
        let mut model = Model::default();
        tool.on_press(&mut model, 10.0, 10.0, false, false);
        // State stays at default — no handler ran.
        assert_eq!(tool.tool_state("x"), &serde_json::json!(0));
    }

    #[test]
    fn activate_resets_state_and_fires_on_enter() {
        let raw = serde_json::json!({
            "id": "t",
            "state": {
                "mode": { "default": "idle" },
                "counter": { "default": 0 }
            },
            "handlers": {
                "on_enter": [
                    { "set": { "tool.t.mode": "'ready'" } }
                ]
            }
        });
        let spec = ToolSpec::from_workspace_tool(&raw).unwrap();
        let mut tool = YamlTool::new(spec);
        // Mutate state so activate's reset is observable.
        tool.store
            .set_tool("t", "counter", serde_json::json!(99));
        let mut model = Model::default();
        tool.activate(&mut model);
        // counter was reset to default, mode was written by on_enter.
        assert_eq!(tool.tool_state("counter"), &serde_json::json!(0));
        assert_eq!(tool.tool_state("mode"), &serde_json::json!("ready"));
    }

    #[test]
    fn deactivate_fires_on_leave() {
        let raw = serde_json::json!({
            "id": "t",
            "state": { "mode": { "default": "active" } },
            "handlers": {
                "on_leave": [
                    { "set": { "tool.t.mode": "'gone'" } }
                ]
            }
        });
        let spec = ToolSpec::from_workspace_tool(&raw).unwrap();
        let mut tool = YamlTool::new(spec);
        let mut model = Model::default();
        tool.deactivate(&mut model);
        assert_eq!(tool.tool_state("mode"), &serde_json::json!("gone"));
    }

    /// What the Gradient tool draws over the drawing, against the reference's
    /// places on the screen (`test_fixtures/gradient_tool/overlay.json`): each
    /// handle's mark in its own form, a radial's oval, the lines between them,
    /// and nothing where nothing has handles. Swift reads the same corpus.
    #[test]
    fn gradient_tool_overlay_corpus() {
        use crate::geometry::element::PathCommand;
        use crate::painter::recording::{Command, RecordingPainter};
        type P = (f64, f64);
        let fixture = |p: &str| std::fs::read_to_string(format!("{}/../test_fixtures/{p}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let corpus: serde_json::Value = serde_json::from_str(&fixture("gradient_tool/overlay.json")).unwrap();
        let point = |v: &serde_json::Value| (v[0].as_f64().unwrap(), v[1].as_f64().unwrap());
        let near = |a: &P, b: &P| (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3;
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        let cases = corpus["cases"].as_array().unwrap();
        assert!(cases.len() >= 13);
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let mut doc = match case["setup_test_json"].as_str() {
                Some(f) => crate::geometry::test_json::test_json_to_document(&fixture(&format!("expected/{f}"))),
                None => crate::geometry::svg::svg_to_document(&fixture(&format!("svg/{}", case["setup_svg"].as_str().unwrap()))),
            };
            doc.selection = case["selection"].as_array().unwrap().iter().map(|p| {
                crate::document::document::ElementSelection::all(p.as_array().unwrap().iter().map(|i| i.as_u64().unwrap() as usize).collect())
            }).collect();
            let mut model = Model::new(doc, None);
            let view = |k: &str| case["view"][k].as_f64().unwrap();
            (model.zoom_level, model.view_offset_x, model.view_offset_y) = (view("zoom_level"), view("view_offset_x"), view("view_offset_y"));
            let mut tool = YamlTool::from_workspace_tool(ws.data().pointer("/tools/gradient").unwrap()).unwrap();
            tool.activate(&mut model);
            tool.sync_global_state(serde_json::json!({"fill_on_top": case["fill_on_top"]}).as_object().unwrap());
            let mut rec = RecordingPainter::new();
            let mut ctx = OverlayCtx::new(&mut rec);
            tool.draw_overlay(&model, &mut ctx);
            ctx.finish();
            let points = |path: &[PathCommand]| -> Vec<P> {
                path.iter().filter_map(|c| match c { PathCommand::MoveTo { x, y } | PathCommand::LineTo { x, y } => Some((*x, *y)), _ => None }).collect()
            };
            let (mut marks, mut lines, mut ovals): (Vec<(&str, P)>, Vec<Vec<P>>, Vec<Vec<P>>) = Default::default();
            for c in rec.commands() {
                match c {
                    Command::FillEllipseArc { arc, .. } => marks.push((if arc.rx > 4.0 { "circle" } else { "small circle" }, (arc.cx, arc.cy))),
                    Command::FillPath { path, .. } => {
                        let p = points(path);
                        let mid = (p.iter().map(|q| q.0).sum::<f64>() / 4.0, p.iter().map(|q| q.1).sum::<f64>() / 4.0);
                        marks.push((if (p[0].0 - mid.0).abs() < 1e-9 { "diamond" } else { "square" }, mid));
                    }
                    // The blue line, over its white casing.
                    Command::StrokePath { path, stroke, .. } if stroke.width == 1.0 => {
                        let p = points(path);
                        if p.len() == 2 { lines.push(p) } else { ovals.push([0, 1, 2, 3].map(|k| p[k * p.len() / 4]).to_vec()) }
                    }
                    _ => {}
                }
            }
            let at = |h: &str| case["marks"].get(h).map(point);
            let form = |h: &str| match h { "start" | "center" => "circle", "end" | "first" => "square", "second" => "small circle", _ => "diamond" };
            let want: Vec<(&str, P)> = case["marks"].as_object().unwrap().iter().map(|(h, p)| (form(h), point(p))).collect();
            assert_eq!(marks.len(), want.len(), "{name}: {marks:?}");
            for (f, p) in &want {
                assert!(marks.iter().any(|(g, q)| f == g && near(p, q)), "{name}: a {f} at {p:?} in {marks:?}");
            }
            let joined: Vec<Vec<P>> = [("start", "end"), ("center", "first"), ("center", "focus")].iter()
                .filter_map(|(a, b)| Some(vec![at(a)?, at(b)?])).collect();
            assert_eq!(lines.len(), joined.len(), "{name}: {lines:?}");
            assert!(lines.iter().zip(&joined).all(|(l, w)| l.iter().zip(w).all(|(a, b)| near(a, b))), "{name}: {lines:?}");
            let oval: Vec<P> = case["oval"].as_array().unwrap().iter().map(point).collect();
            assert_eq!(ovals.len(), usize::from(!oval.is_empty()), "{name}: {ovals:?}");
            assert!(ovals.iter().all(|o| o.iter().zip(&oval).all(|(a, b)| near(a, b))), "{name}: {ovals:?}, not {oval:?}");
        }
    }

    /// Another tool chosen during a smoothing drag keeps the work, as one step
    /// committed THEN: a gesture left in flight would take the next tool's
    /// edits into it (row 526). Swift: `leavingTheToolEndsItsGesture`.
    #[test]
    fn leaving_the_tool_ends_its_gesture() {
        let svg = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../test_fixtures/svg/zigzag_path.svg")).unwrap();
        let mut model = Model::new(crate::geometry::svg::svg_to_document(&svg), None);
        crate::document::controller::Controller::select_element(&mut model, &vec![0, 0]);
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        let mut tool = YamlTool::from_workspace_tool(ws.data().pointer("/tools/smooth").unwrap()).unwrap();
        tool.activate(&mut model);
        tool.on_press(&mut model, -60.0, 27.0, false, false);
        tool.on_move(&mut model, -30.0, 27.0, false, false, true);
        assert_eq!(model.journal().len(), 0, "CONTROL: the drag is in flight");
        tool.deactivate(&mut model);
        assert_eq!(model.journal().len(), 1);
    }

    #[test]
    fn cursor_override_reads_spec() {
        let raw = serde_json::json!({
            "id": "t",
            "cursor": "crosshair"
        });
        let tool = YamlTool::new(ToolSpec::from_workspace_tool(&raw).unwrap());
        assert_eq!(tool.cursor_css_override(), Some("crosshair".to_string()));
    }

    #[test]
    fn zoom_tool_scrubby_drag_uses_initial_view_state_from_tool_store() {
        // doc.zoom.scrubby anchors the new zoom + pan at the
        // pre-drag baseline, which it reads via
        // read_tool_zoom_state(store, ...). Bug: previously it
        // read from the dispatch ctx, which only carries
        // {event, active_document, preferences} -- no `tool`
        // namespace -- so initial_zoom defaulted to 1.0 and
        // initial_offx/y to 0.0, regardless of the model's
        // actual pre-drag view state. With view_offset != 0
        // (always the case post-center_view_on_current_artboard)
        // the very first scrubby move reanchored from the wrong
        // origin and the artboard "jumped".
        use crate::interpreter::workspace::Workspace;
        let ws = Workspace::load().expect("embedded workspace must parse");
        let zoom_spec = ws.data().get("tools").and_then(|t| t.get("zoom"))
            .expect("workspace must declare a zoom tool");
        let spec = ToolSpec::from_workspace_tool(zoom_spec).unwrap();
        let mut tool = YamlTool::new(spec);
        let mut model = Model::default();
        model.viewport_w = 800.0;
        model.viewport_h = 600.0;
        // Centered Letter would land here; what matters is that
        // these are the values the scrubby anchor must read back.
        model.zoom_level    = 1.0;
        model.view_offset_x = 100.0;
        model.view_offset_y = 50.0;

        tool.activate(&mut model);
        // Press at (200, 200), then move 1 px to start a drag
        // (still under the 4-px move threshold so no zoom yet),
        // then move past the threshold to trigger scrubby.
        tool.on_press(&mut model, 200.0, 200.0, false, false);
        tool.on_move(&mut model, 210.0, 200.0, false, false, true);

        // Sanity: the document point that was under the press
        // (in initial coordinates) should still be near the press
        // after the scrubby move. With initial_offx wrongly
        // defaulted to 0.0 the press anchor would land hundreds of
        // px off and the artboard "jumps".
        let z = model.zoom_level;
        let doc_x_under_press = (200.0 - model.view_offset_x) / z;
        let initial_doc_x_under_press = (200.0 - 100.0) / 1.0; // = 100
        assert!(
            (doc_x_under_press - initial_doc_x_under_press).abs() < 0.5,
            "scrubby should keep press anchored: doc_x under press now \
             {doc_x_under_press} vs initial {initial_doc_x_under_press} \
             (zoom={z}, off=({}, {}))",
            model.view_offset_x, model.view_offset_y,
        );
    }

    /// The Zoom tool's rectangle says what a marquee will fit; a drag that zooms as it goes
    /// (`preferences.viewport.scrubby_zoom`, the default) has none.
    #[test]
    fn a_zoom_drag_draws_its_rectangle_only_when_it_is_a_marquee() {
        use crate::interpreter::preferences::load_overrides_json;
        use crate::painter::recording::RecordingPainter;
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        let drawn = |overrides: &str| {
            load_overrides_json(overrides);
            let mut tool = YamlTool::from_workspace_tool(ws.data().pointer("/tools/zoom").unwrap()).unwrap();
            let mut model = Model::default();
            tool.activate(&mut model);
            tool.on_press(&mut model, 10.0, 10.0, false, false);
            tool.on_move(&mut model, 50.0, 40.0, false, false, true);
            let mut rec = RecordingPainter::new();
            let mut ctx = OverlayCtx::new(&mut rec);
            tool.draw_overlay(&model, &mut ctx);
            ctx.finish();
            load_overrides_json("{}");
            !rec.commands().is_empty()
        };
        assert!(drawn(r#"{"viewport.scrubby_zoom": false}"#), "a marquee has its rectangle");
        assert!(!drawn("{}"), "a drag that zooms as it goes has none");
    }

    #[test]
    fn zoom_tool_click_dispatches_zoom_in_action() {
        // Reproduces the Zoom-tool click-to-zoom flow end-to-end:
        // on_mouseup with no significant motion fires
        // `dispatch: { action: zoom_in, params: {anchor_x, anchor_y} }`.
        // Without the workspace actions catalog plumbed into
        // YamlTool::dispatch, that dispatch silently no-ops and the
        // model's zoom_level stays at 1.0.
        use crate::interpreter::workspace::Workspace;
        let ws = Workspace::load().expect("embedded workspace must parse");
        let zoom_spec = ws.data().get("tools").and_then(|t| t.get("zoom"))
            .expect("workspace must declare a zoom tool");
        let spec = ToolSpec::from_workspace_tool(zoom_spec).unwrap();
        let mut tool = YamlTool::new(spec);
        let mut model = Model::default();
        model.viewport_w = 800.0;
        model.viewport_h = 600.0;
        let z_before = model.zoom_level;
        assert_eq!(z_before, 1.0, "default zoom is 1.0");

        // Activate the tool so on_enter seeds tool state defaults.
        tool.activate(&mut model);
        // Simulate a press-then-immediate-release at the same point
        // (no motion → click branch in on_mouseup).
        tool.on_press(&mut model, 100.0, 100.0, false, false);
        tool.on_release(&mut model, 100.0, 100.0, false, false);

        assert!(
            model.zoom_level > z_before,
            "click should zoom in; zoom_level={} (expected > 1.0)",
            model.zoom_level,
        );
    }

    #[test]
    fn hand_pan_uses_initial_view_offset_from_active_document() {
        // Reproduces the hand-tool drag flow: on_mousedown captures
        // active_document.view_offset_x as initial_offx; on_mousemove
        // doc.pan.apply uses initial + (cursor - press). After a 30 px
        // drag from a 100 px starting offset the new view_offset_x
        // must be 130, not 30 (which would mean the dispatch ctx
        // resolved active_document.view_offset_x to 0/Null).
        let raw = serde_json::json!({
            "id": "hand",
            "state": {
                "press_x":      { "default": 0.0 },
                "initial_offx": { "default": 0.0 },
            },
            "handlers": {
                "on_mousedown": [
                    { "set": { "tool.hand.press_x":      "event.x" } },
                    { "set": { "tool.hand.initial_offx": "active_document.view_offset_x" } }
                ],
                "on_mousemove": [
                    { "doc.pan.apply": {
                        "press_x":      "tool.hand.press_x",
                        "press_y":      "0.0",
                        "cursor_x":     "event.x",
                        "cursor_y":     "0.0",
                        "initial_offx": "tool.hand.initial_offx",
                        "initial_offy": "0.0",
                    }}
                ]
            }
        });
        let spec = ToolSpec::from_workspace_tool(&raw).unwrap();
        let mut tool = YamlTool::new(spec);
        let mut model = Model::default();
        model.view_offset_x = 100.0;

        tool.on_press(&mut model, 50.0, 0.0, false, false);
        tool.on_move(&mut model, 80.0, 0.0, false, false, true);

        assert_eq!(
            model.view_offset_x, 130.0,
            "view_offset_x should be initial (100) + drag delta (30)",
        );
    }

    #[test]
    fn on_press_dispatches_doc_effects_against_real_model() {
        // Handler: doc.snapshot, then doc.clear_selection. Verify both
        // landed on the model.
        let raw = serde_json::json!({
            "id": "clearer",
            "handlers": {
                "on_mousedown": [
                    { "doc.snapshot": {} },
                    { "doc.clear_selection": {} }
                ]
            }
        });
        let spec = ToolSpec::from_workspace_tool(&raw).unwrap();
        let mut tool = YamlTool::new(spec);
        let mut model = model_with_rect_at(10.0, 10.0, 20.0, 20.0);
        Controller::select_element(&mut model, &vec![0, 0]);
        assert!(!model.document().selection.is_empty());
        assert!(!model.can_undo());

        tool.on_press(&mut model, 5.0, 5.0, false, false);

        assert!(model.can_undo(), "doc.snapshot should push undo");
        assert!(
            model.document().selection.is_empty(),
            "doc.clear_selection should empty selection",
        );
    }

    #[test]
    fn on_press_hit_test_finds_element_under_point() {
        // hit_test is a doc-aware primitive that needs the Model's
        // document registered. YamlTool::dispatch does this.
        let raw = serde_json::json!({
            "id": "probe",
            "state": { "hit_path": { "default": [] } },
            "handlers": {
                "on_mousedown": [
                    {
                        "let": { "hit": "hit_test(event.x, event.y)" },
                        "in": [
                            // If we hit something, record non-null marker;
                            // otherwise stays as the default empty list.
                            { "if": {
                                "condition": "hit != null",
                                "then": [
                                    { "set": { "tool.probe.hit_path": "hit" } }
                                ],
                                "else": []
                            }}
                        ]
                    }
                ]
            }
        });
        let spec = ToolSpec::from_workspace_tool(&raw).unwrap();
        let mut tool = YamlTool::new(spec);
        let mut model = model_with_rect_at(10.0, 10.0, 20.0, 20.0);
        // Hit inside the rect (bounds 10..30 × 10..30).
        tool.on_press(&mut model, 15.0, 15.0, false, false);
        let hit = tool.tool_state("hit_path");
        // hit_path was written from a Path value, which serializes as
        // {"__path__": [0, 0]}.
        assert_eq!(
            hit,
            &serde_json::json!({"__path__": [0, 0]}),
            "hit_test on a rect under the cursor should yield its path",
        );
    }

    #[test]
    fn on_move_receives_dragging_flag_in_scope() {
        // Handler reads `event.dragging` and sets a tool flag.
        let raw = serde_json::json!({
            "id": "t",
            "state": { "was_dragging": { "default": false } },
            "handlers": {
                "on_mousemove": [
                    { "set": { "tool.t.was_dragging": "event.dragging" } }
                ]
            }
        });
        let spec = ToolSpec::from_workspace_tool(&raw).unwrap();
        let mut tool = YamlTool::new(spec);
        let mut model = Model::default();
        tool.on_move(&mut model, 1.0, 2.0, false, false, true);
        assert_eq!(
            tool.tool_state("was_dragging"),
            &serde_json::json!(true),
        );
    }

    #[test]
    fn on_release_dispatches_mouseup_handler() {
        let raw = serde_json::json!({
            "id": "t",
            "state": { "released_at": { "default": 0 } },
            "handlers": {
                "on_mouseup": [
                    { "set": { "tool.t.released_at": "event.x" } }
                ]
            }
        });
        let spec = ToolSpec::from_workspace_tool(&raw).unwrap();
        let mut tool = YamlTool::new(spec);
        let mut model = Model::default();
        tool.on_release(&mut model, 33.0, 44.0, false, false);
        assert_eq!(tool.tool_state("released_at"), &serde_json::json!(33));
    }

    #[test]
    fn parses_real_selection_yaml() {
        // Smoke-test against the actual compiled workspace tool spec
        // to catch shape drift between the YAML authoring and this
        // parser. Loads workspace.json and picks out the selection tool.
        use std::fs;
        use std::path::PathBuf;
        let workspace_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !workspace_path.exists() {
            // Skip silently if the compiled workspace isn't present;
            // the main CI lane always generates it before the Rust step.
            return;
        }
        let raw = fs::read_to_string(&workspace_path).unwrap();
        let ws: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let sel_spec = ws
            .get("tools")
            .and_then(|t| t.get("selection"))
            .expect("selection tool should live at tools.selection");
        let parsed = ToolSpec::from_workspace_tool(sel_spec)
            .expect("selection tool should parse into ToolSpec");
        assert_eq!(parsed.id, "selection");
        // Should have at least on_mousedown / on_mousemove / on_mouseup.
        for ev in ["on_mousedown", "on_mousemove", "on_mouseup"] {
            assert!(
                !parsed.handler(ev).is_empty(),
                "selection.yaml should declare a non-empty {ev} handler",
            );
        }
        // Should have the marquee overlay.
        assert!(!parsed.overlay.is_empty(), "selection.yaml declares an overlay");
        // state_defaults should include 'mode' with a sensible default.
        assert_eq!(
            parsed.state_defaults.get("mode"),
            Some(&serde_json::json!("idle")),
        );
    }

    // ── Selection tool behavioral tests ────────────────────────────
    //
    // These started as Phase-4 parity ports of the six cases in
    // jas_dioxus/src/tools/selection_tool.rs::tests (since deleted in
    // Phase 5), plus Alt+drag cases added once that path lived in
    // selection.yaml. Run against a YamlTool constructed from the
    // actual selection.yaml — the only selection tool now. They
    // guard the canvas Selection UX against future YAML edits.
    //
    // Two test-shape differences from the native cases:
    //
    // 1. Marquee tests insert an on_move(end_x, end_y) between
    //    on_press and on_release. The native tool uses the release
    //    x/y directly to compute the marquee rect, while the YAML
    //    spec reads tool.selection.marquee_end_{x,y} which is only
    //    updated in on_mousemove. In real UI the browser always
    //    delivers mousemove between mousedown and mouseup; tests
    //    must simulate it.
    //
    // 2. move_selection matches native exactly — press, two moves,
    //    release. The YAML spec transitions mode to drag_move on
    //    any press that hits an element (no DRAG_THRESHOLD), so
    //    even the first move applies a translation. The test
    //    expectations land on the same end position because the
    //    delta accumulation works out identically for the moves
    //    the test performs.

    fn selection_yaml_tool() -> Option<YamlTool> {
        use std::fs;
        use std::path::PathBuf;
        let ws_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !ws_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&ws_path).ok()?;
        let ws: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let spec_json = ws.get("tools")?.get("selection")?;
        YamlTool::from_workspace_tool(spec_json)
    }

    fn selection_parity_model() -> Model {
        // One-layer document with a single 20x20 rect at (50, 50).
        // Matches the fixture the deleted selection_tool.rs tests used.
        model_with_rect_at(50.0, 50.0, 20.0, 20.0)
    }

    #[test]
    fn selection_parity_marquee_select() {
        let Some(mut tool) = selection_yaml_tool() else { return };
        let mut model = selection_parity_model();
        // Marquee covering the rect: (45,45) → (75,75).
        tool.on_press(&mut model, 45.0, 45.0, false, false);
        tool.on_move(&mut model, 75.0, 75.0, false, false, true);
        tool.on_release(&mut model, 75.0, 75.0, false, false);
        assert!(!model.document().selection.is_empty());
    }

    #[test]
    fn selection_parity_marquee_miss() {
        let Some(mut tool) = selection_yaml_tool() else { return };
        let mut model = selection_parity_model();
        // Marquee away from rect: (0,0) → (10,10).
        tool.on_press(&mut model, 0.0, 0.0, false, false);
        tool.on_move(&mut model, 10.0, 10.0, false, false, true);
        tool.on_release(&mut model, 10.0, 10.0, false, false);
        assert!(model.document().selection.is_empty());
    }

    #[test]
    fn selection_parity_click_selects_element() {
        let Some(mut tool) = selection_yaml_tool() else { return };
        let mut model = selection_parity_model();
        // Click inside the rect's bounds: (55,55).
        tool.on_press(&mut model, 55.0, 55.0, false, false);
        tool.on_release(&mut model, 55.0, 55.0, false, false);
        assert!(!model.document().selection.is_empty());
    }

    #[test]
    fn selection_parity_click_on_empty_canvas_clears_selection() {
        let Some(mut tool) = selection_yaml_tool() else { return };
        let mut model = selection_parity_model();
        Controller::select_element(&mut model, &vec![0, 0]);
        assert!(!model.document().selection.is_empty());
        // Click on empty canvas, no shift → selection cleared.
        tool.on_press(&mut model, 5.0, 5.0, false, false);
        tool.on_release(&mut model, 5.0, 5.0, false, false);
        assert!(
            model.document().selection.is_empty(),
            "selection should be cleared after click on empty canvas",
        );
    }

    #[test]
    fn selection_parity_shift_click_on_empty_canvas_keeps_selection() {
        let Some(mut tool) = selection_yaml_tool() else { return };
        let mut model = selection_parity_model();
        Controller::select_element(&mut model, &vec![0, 0]);
        // Shift+click on empty canvas — selection preserved.
        tool.on_press(&mut model, 5.0, 5.0, true, false);
        tool.on_release(&mut model, 5.0, 5.0, true, false);
        assert!(
            !model.document().selection.is_empty(),
            "shift-click on empty canvas should not clear the selection",
        );
    }

    // ── parse_style (Phase 3d) ─────────────────────────────────────

    #[test]
    fn parse_style_empty_string() {
        let s = parse_style("");
        assert_eq!(s, OverlayStyle::default());
    }

    #[test]
    fn parse_style_extracts_stroke_and_fill() {
        let s = parse_style("stroke: #4a90d9; fill: rgba(74,144,217,0.08);");
        assert_eq!(s.stroke.as_deref(), Some("#4a90d9"));
        assert_eq!(s.fill.as_deref(), Some("rgba(74,144,217,0.08)"));
    }

    #[test]
    fn parse_style_extracts_stroke_width() {
        let s = parse_style("stroke: black; stroke-width: 1.5;");
        assert_eq!(s.stroke_width, Some(1.5));
    }

    #[test]
    fn parse_style_dasharray_space_separated() {
        let s = parse_style("stroke-dasharray: 4 4");
        assert_eq!(s.stroke_dasharray, Some(vec![4.0, 4.0]));
    }

    #[test]
    fn parse_style_dasharray_comma_separated() {
        let s = parse_style("stroke-dasharray: 2, 4, 6");
        assert_eq!(s.stroke_dasharray, Some(vec![2.0, 4.0, 6.0]));
    }

    #[test]
    fn parse_style_ignores_unknown_properties() {
        let s = parse_style("fill: red; some-unknown: value; stroke: blue;");
        assert_eq!(s.fill.as_deref(), Some("red"));
        assert_eq!(s.stroke.as_deref(), Some("blue"));
    }

    #[test]
    fn parse_style_ignores_malformed_rules() {
        // Missing colons, random whitespace — should not crash.
        let s = parse_style("fill: red; garbage-without-colon; stroke: blue; ;");
        assert_eq!(s.fill.as_deref(), Some("red"));
        assert_eq!(s.stroke.as_deref(), Some("blue"));
    }

    #[test]
    fn parse_style_selection_marquee_full() {
        // The real style string from selection.yaml.
        let s = parse_style(
            "stroke: #4a90d9; stroke-width: 1; \
             stroke-dasharray: 4 4; fill: rgba(74,144,217,0.08);",
        );
        assert_eq!(s.stroke.as_deref(), Some("#4a90d9"));
        assert_eq!(s.stroke_width, Some(1.0));
        assert_eq!(s.stroke_dasharray, Some(vec![4.0, 4.0]));
        assert_eq!(s.fill.as_deref(), Some("rgba(74,144,217,0.08)"));
    }

    #[test]
    fn parse_style_trims_whitespace_around_values() {
        let s = parse_style("stroke :   #000 ; fill :#fff;");
        assert_eq!(s.stroke.as_deref(), Some("#000"));
        assert_eq!(s.fill.as_deref(), Some("#fff"));
    }

    // ── eval_number_field for overlay geometry fields ──────────────

    #[test]
    fn eval_number_field_json_number() {
        let ctx = serde_json::json!({});
        assert_eq!(
            eval_number_field(&ctx, Some(&serde_json::json!(42))),
            42.0,
        );
    }

    #[test]
    fn eval_number_field_string_expr() {
        let ctx = serde_json::json!({ "tool": { "t": { "x": 17 } } });
        assert_eq!(
            eval_number_field(
                &ctx,
                Some(&serde_json::json!("tool.t.x")),
            ),
            17.0,
        );
    }

    #[test]
    fn eval_number_field_missing_is_zero() {
        let ctx = serde_json::json!({});
        assert_eq!(eval_number_field(&ctx, None), 0.0);
    }

    #[test]
    fn eval_number_field_non_number_result_is_zero() {
        let ctx = serde_json::json!({});
        assert_eq!(
            eval_number_field(&ctx, Some(&serde_json::json!("\"abc\""))),
            0.0,
        );
    }

    #[test]
    fn selection_parity_move_selection() {
        let Some(mut tool) = selection_yaml_tool() else { return };
        let mut model = selection_parity_model();
        // Pre-select the rect.
        Controller::select_element(&mut model, &vec![0, 0]);
        // Press on it, then two moves, then release. Final position
        // should match the native tool's (60, 60) end state.
        tool.on_press(&mut model, 60.0, 60.0, false, false);
        tool.on_move(&mut model, 65.0, 65.0, false, false, true);
        tool.on_move(&mut model, 70.0, 70.0, false, false, true);
        tool.on_release(&mut model, 70.0, 70.0, false, false);
        let elem = &model.document().layers[0].children().unwrap()[0];
        if let Element::Rect(r) = &**elem {
            assert_eq!(r.x, 60.0);
            assert_eq!(r.y, 60.0);
        } else {
            panic!("expected Rect element");
        }
    }

    #[test]
    fn selection_parity_alt_drag_copies_element() {
        // Alt+drag: first move produces a copy at the drag offset and
        // re-selects the copy; subsequent moves translate the copy
        // further. The original stays where it was. The alt_held +
        // copied flag dance lives in selection.yaml's on_mousemove
        // handler (the deleted selection_tool.rs had it inline).
        let Some(mut tool) = selection_yaml_tool() else { return };
        let mut model = selection_parity_model();
        Controller::select_element(&mut model, &vec![0, 0]);
        let children_before =
            model.document().layers[0].children().unwrap().len();
        // Press *with alt held*, two moves, release. End deltas are
        // the same as selection_parity_move_selection (dx=10, dy=10
        // cumulative), but the YAML handler branches into
        // doc.copy_selection on the first move because alt_held was
        // captured at press time.
        tool.on_press(&mut model, 60.0, 60.0, false, true);
        tool.on_move(&mut model, 65.0, 65.0, false, true, true);
        tool.on_move(&mut model, 70.0, 70.0, false, true, true);
        tool.on_release(&mut model, 70.0, 70.0, false, true);

        let children = model.document().layers[0].children().unwrap();
        assert_eq!(
            children.len(),
            children_before + 1,
            "alt+drag should have inserted exactly one copy",
        );

        // The original is at index 0, unchanged at (50, 50).
        if let Element::Rect(r) = &*children[0] {
            assert_eq!(r.x, 50.0, "original x should be unchanged");
            assert_eq!(r.y, 50.0, "original y should be unchanged");
        } else {
            panic!("expected Rect at index 0");
        }

        // The copy is at index 1, translated to (60, 60) — same end
        // position as selection_parity_move_selection. The copy
        // happens at (+5, +5) on the first move, then the second move
        // translates by (+5, +5) more.
        if let Element::Rect(r) = &*children[1] {
            assert_eq!(r.x, 60.0, "copy should be at dx=10 offset");
            assert_eq!(r.y, 60.0, "copy should be at dy=10 offset");
        } else {
            panic!("expected Rect at index 1 (the copy)");
        }

        // Selection is now the copy, not the original.
        let sel = &model.document().selection;
        assert_eq!(sel.len(), 1);
        assert_eq!(sel[0].path, vec![0, 1]);
    }

    // ── Rect tool behavioral tests ─────────────────────────────────
    //
    // Ports of the 4 cases in the deleted jas_dioxus/src/tools/rect_tool.rs
    // tests, run against a YamlTool constructed from workspace/tools/rect.yaml.
    // Native RectTool only committed the new rect on mouseup (with a
    // zero-size check) and used model.default_fill / default_stroke.
    // rect.yaml matches that flow — doc.add_element's fill/stroke
    // fallthrough pulls from the Model.

    fn rect_yaml_tool() -> Option<YamlTool> {
        use std::fs;
        use std::path::PathBuf;
        let ws_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !ws_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&ws_path).ok()?;
        let ws: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let spec_json = ws.get("tools")?.get("rect")?;
        YamlTool::from_workspace_tool(spec_json)
    }

    fn empty_layer_model() -> Model {
        use crate::document::document::Document;
        use crate::geometry::element::LayerElem;
        let layer = Element::Layer(LayerElem {
            children: vec![],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        Model::new(
            Document {
                layers: vec![layer],
                selected_layer: 0,
                selection: Vec::new(),
                ..Document::default()
            },
            None,
        )
    }

    #[test]
    fn rect_parity_draw_rect() {
        let Some(mut tool) = rect_yaml_tool() else { return };
        let mut model = empty_layer_model();
        // Press at (10, 20), drag to (110, 70), release: 100x50 rect
        // with top-left at (10, 20).
        tool.on_press(&mut model, 10.0, 20.0, false, false);
        tool.on_move(&mut model, 110.0, 70.0, false, false, true);
        tool.on_release(&mut model, 110.0, 70.0, false, false);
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
    fn rect_parity_zero_size_rect_not_created() {
        let Some(mut tool) = rect_yaml_tool() else { return };
        let mut model = empty_layer_model();
        // Press and release at the same point — no movement, no rect.
        tool.on_press(&mut model, 10.0, 20.0, false, false);
        tool.on_release(&mut model, 10.0, 20.0, false, false);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            0,
        );
    }

    #[test]
    fn rect_parity_negative_drag_normalizes() {
        let Some(mut tool) = rect_yaml_tool() else { return };
        let mut model = empty_layer_model();
        // Press at (100, 80), drag back to (10, 20). End rect should
        // be normalized to (10, 20, 90, 60).
        tool.on_press(&mut model, 100.0, 80.0, false, false);
        tool.on_move(&mut model, 10.0, 20.0, false, false, true);
        tool.on_release(&mut model, 10.0, 20.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        if let Element::Rect(r) = &*children[0] {
            assert_eq!(r.x, 10.0);
            assert_eq!(r.y, 20.0);
            assert_eq!(r.width, 90.0);
            assert_eq!(r.height, 60.0);
        } else {
            panic!("expected Rect");
        }
    }

    // ── Ellipse tool behavioral tests ──────────────────────────────
    //
    // Mirror the rect parity cases against workspace/tools/ellipse.yaml.
    // Ellipse fits the press→release bounding box: cx/cy at the center,
    // rx/ry at half each dimension. Zero-size click suppressed.

    fn ellipse_yaml_tool() -> Option<YamlTool> {
        use std::fs;
        use std::path::PathBuf;
        let ws_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !ws_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&ws_path).ok()?;
        let ws: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let spec_json = ws.get("tools")?.get("ellipse")?;
        YamlTool::from_workspace_tool(spec_json)
    }

    #[test]
    fn ellipse_parity_draw_ellipse() {
        let Some(mut tool) = ellipse_yaml_tool() else { return };
        let mut model = empty_layer_model();
        // Press at (10, 20), drag to (110, 70), release: bbox is
        // 100×50; ellipse fits with cx=60, cy=45, rx=50, ry=25.
        tool.on_press(&mut model, 10.0, 20.0, false, false);
        tool.on_move(&mut model, 110.0, 70.0, false, false, true);
        tool.on_release(&mut model, 110.0, 70.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        if let Element::Ellipse(e) = &*children[0] {
            assert_eq!(e.cx, 60.0);
            assert_eq!(e.cy, 45.0);
            assert_eq!(e.rx, 50.0);
            assert_eq!(e.ry, 25.0);
        } else {
            panic!("expected Ellipse");
        }
    }

    #[test]
    fn ellipse_parity_zero_size_not_created() {
        let Some(mut tool) = ellipse_yaml_tool() else { return };
        let mut model = empty_layer_model();
        tool.on_press(&mut model, 10.0, 20.0, false, false);
        tool.on_release(&mut model, 10.0, 20.0, false, false);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            0,
        );
    }

    #[test]
    fn ellipse_parity_negative_drag_yields_positive_radii() {
        let Some(mut tool) = ellipse_yaml_tool() else { return };
        let mut model = empty_layer_model();
        // Press at (100, 80), drag back to (10, 20). Ellipse rx/ry must
        // be positive (abs of the deltas).
        tool.on_press(&mut model, 100.0, 80.0, false, false);
        tool.on_move(&mut model, 10.0, 20.0, false, false, true);
        tool.on_release(&mut model, 10.0, 20.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        if let Element::Ellipse(e) = &*children[0] {
            assert_eq!(e.cx, 55.0);
            assert_eq!(e.cy, 50.0);
            assert_eq!(e.rx, 45.0);
            assert_eq!(e.ry, 30.0);
        } else {
            panic!("expected Ellipse");
        }
    }

    // ── Partial Selection tool behavioral tests ──────────────────

    fn partial_selection_yaml_tool() -> Option<YamlTool> {
        use std::fs;
        use std::path::PathBuf;
        let ws_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !ws_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&ws_path).ok()?;
        let ws: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let spec_json = ws.get("tools")?.get("partial_selection")?;
        YamlTool::from_workspace_tool(spec_json)
    }

    fn model_with_rect_element() -> Model {
        // Rect at (0, 0) 10x10 — control points:
        //   0 = (0, 0)   top-left
        //   1 = (10, 0)  top-right
        //   2 = (10, 10) bottom-right
        //   3 = (0, 10)  bottom-left
        model_with_rect_at(0.0, 0.0, 10.0, 10.0)
    }

    #[test]
    fn partial_selection_parity_click_on_cp_selects_it() {
        let Some(mut tool) = partial_selection_yaml_tool() else { return };
        let mut model = model_with_rect_element();
        // Click on CP 0 at (0, 0).
        tool.on_press(&mut model, 0.0, 0.0, false, false);
        tool.on_release(&mut model, 0.0, 0.0, false, false);
        let sel = &model.document().selection;
        assert_eq!(sel.len(), 1);
        assert_eq!(sel[0].path, vec![0, 0]);
        // The selection kind should include cp 0.
        assert!(sel[0].kind.contains(0));
        // A selection is not an edit, as the lasso's and the wand's specs say.
        // This arm asserted the opposite until 2026-12-18.
        assert!(!model.can_undo() && !model.is_modified());
    }

    #[test]
    fn partial_selection_parity_click_empty_starts_marquee() {
        let Some(mut tool) = partial_selection_yaml_tool() else { return };
        let mut model = model_with_rect_element();
        // Click far from any CP.
        tool.on_press(&mut model, 500.0, 500.0, false, false);
        // Mode should be "marquee".
        assert_eq!(
            tool.tool_state("mode"),
            &serde_json::json!("marquee"),
        );
        // Release at a far position to commit the marquee.
        tool.on_release(&mut model, 600.0, 600.0, false, false);
        // No hits → no selection.
        assert!(model.document().selection.is_empty());
    }

    #[test]
    fn partial_selection_parity_marquee_picks_control_points() {
        let Some(mut tool) = partial_selection_yaml_tool() else { return };
        let mut model = model_with_rect_element();
        // Marquee covering the rect's CPs (all at 0 or 10 in x and y).
        tool.on_press(&mut model, -5.0, -5.0, false, false);
        tool.on_move(&mut model, 15.0, 15.0, false, false, true);
        tool.on_release(&mut model, 15.0, 15.0, false, false);
        // All 4 CPs of the rect should be selected (partial_select_rect
        // with extend=false replaces selection).
        let sel = &model.document().selection;
        assert_eq!(sel.len(), 1);
        assert_eq!(sel[0].path, vec![0, 0]);
    }

    #[test]
    fn partial_selection_parity_at_press_alt_drag_copies_path() {
        // SEL-132 at-press flow: with all CPs of the rect selected,
        // press on a CP with Alt held, drag past threshold, release.
        // doc.copy_selection should have inserted exactly one copy.
        let Some(mut tool) = partial_selection_yaml_tool() else { return };
        let mut model = model_with_rect_element();
        Controller::select_element(&mut model, &vec![0, 0]);
        let n_before =
            model.document().layers[0].children().unwrap().len();
        tool.on_press(&mut model, 0.0, 0.0, false, true);
        tool.on_move(&mut model, 5.0, 0.0, false, true, true);
        tool.on_move(&mut model, 80.0, 0.0, false, true, true);
        tool.on_release(&mut model, 80.0, 0.0, false, true);
        let n_after =
            model.document().layers[0].children().unwrap().len();
        assert_eq!(
            n_after,
            n_before + 1,
            "alt-at-press drag should produce exactly one copy",
        );
    }

    #[test]
    fn partial_selection_parity_mid_drag_alt_copies_path() {
        // SEL-132 mid-drag flow: press WITHOUT Alt, drag past threshold,
        // press Alt mid-drag, release WITH Alt held. Same outcome as
        // at-press alt: exactly one copy inserted, original stays at
        // its original position (preview-restored on the alt-press
        // transition).
        let Some(mut tool) = partial_selection_yaml_tool() else { return };
        let mut model = model_with_rect_element();
        Controller::select_element(&mut model, &vec![0, 0]);
        let n_before =
            model.document().layers[0].children().unwrap().len();
        tool.on_press(&mut model, 0.0, 0.0, false, false);
        // Past 4-px threshold, no alt yet — snapshot fires, mode=moving,
        // translate by (5,0).
        tool.on_move(&mut model, 5.0, 0.0, false, false, true);
        // Alt pressed mid-drag — entering preview: original snaps back
        // to (0,0,10,10) via doc.preview.restore.
        tool.on_move(&mut model, 10.0, 0.0, false, true, true);
        tool.on_move(&mut model, 80.0, 0.0, false, true, true);
        // Release with Alt still held — commit copy at cursor's
        // release position relative to the press position.
        tool.on_release(&mut model, 80.0, 0.0, false, true);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(
            children.len(),
            n_before + 1,
            "mid-drag alt + release-with-alt should commit exactly one copy",
        );
        // Original at (0,0) unchanged — preview snapped it back.
        if let Element::Rect(r) = &*children[0] {
            assert_eq!(r.x, 0.0, "original x preserved by preview restore");
            assert_eq!(r.y, 0.0, "original y preserved by preview restore");
        } else {
            panic!("expected Rect at index 0 (original)");
        }
        // Copy at (80, 0) — translated by (cursor - press).
        if let Element::Rect(r) = &*children[1] {
            assert_eq!(r.x, 80.0, "copy at cursor x");
            assert_eq!(r.y, 0.0, "copy at cursor y");
        } else {
            panic!("expected Rect at index 1 (copy)");
        }
    }

    #[test]
    fn partial_selection_parity_mid_drag_alt_preview_shows_real_copy() {
        // During the mid-drag alt-preview phase, the document should
        // contain BOTH the original (snapped back to press) AND a real
        // copy at the cursor — so the user sees a moving rendered
        // element, not a bounding-box ghost. ENH-002 follow-up: the
        // user requested visual parity with the at-press alt path.
        let Some(mut tool) = partial_selection_yaml_tool() else { return };
        let mut model = model_with_rect_element();
        Controller::select_element(&mut model, &vec![0, 0]);
        let n_before =
            model.document().layers[0].children().unwrap().len();
        tool.on_press(&mut model, 0.0, 0.0, false, false);
        tool.on_move(&mut model, 5.0, 0.0, false, false, true);
        // Alt pressed mid-drag — enter preview.
        tool.on_move(&mut model, 30.0, 0.0, false, true, true);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(
            children.len(),
            n_before + 1,
            "during preview the document holds original + real copy",
        );
        if let Element::Rect(r) = &*children[0] {
            assert_eq!(r.x, 0.0, "original snapped back to press");
        } else {
            panic!("expected Rect at index 0 (original)");
        }
        if let Element::Rect(r) = &*children[1] {
            assert_eq!(r.x, 30.0, "copy at cursor delta from press");
        } else {
            panic!("expected Rect at index 1 (live copy)");
        }
    }

    #[test]
    fn partial_selection_parity_mid_drag_alt_released_before_mouseup_no_copy() {
        // Press WITHOUT Alt, drag past threshold, press Alt mid-drag,
        // RELEASE Alt before mouseup. Should be a normal move — the
        // exit-preview transition re-applies the cumulative delta so
        // the corner in hand lands at the cursor; no copy is created.
        let Some(mut tool) = partial_selection_yaml_tool() else { return };
        let mut model = model_with_rect_element();
        Controller::select_element(&mut model, &vec![0, 0]);
        let n_before =
            model.document().layers[0].children().unwrap().len();
        tool.on_press(&mut model, 0.0, 0.0, false, false);
        tool.on_move(&mut model, 5.0, 0.0, false, false, true);
        tool.on_move(&mut model, 30.0, 0.0, false, true, true);
        // Alt released before mouseup — exit preview: translate by
        // cumulative-from-press to land the corner at the cursor.
        tool.on_move(&mut model, 50.0, 0.0, false, false, true);
        tool.on_release(&mut model, 50.0, 0.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(
            children.len(),
            n_before,
            "alt-released-before-mouseup is a normal move; no copy",
        );
        // The rect was selected whole, and a drag of a corner takes that corner.
        let before = crate::geometry::element::control_points(
            &model_with_rect_element().document().layers[0].children().unwrap()[0]);
        let after = crate::geometry::element::control_points(&children[0]);
        assert_eq!((before[0], after[0]), ((0.0, 0.0), (50.0, 0.0)), "the corner is at the cursor");
        assert_eq!(after[1..], before[1..], "the others have stayed");
    }

    // ── Path Eraser tool behavioral tests ─────────────────────────

    fn path_eraser_yaml_tool() -> Option<YamlTool> {
        use std::fs;
        use std::path::PathBuf;
        let ws_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !ws_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&ws_path).ok()?;
        let ws: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let spec_json = ws.get("tools")?.get("path_eraser")?;
        YamlTool::from_workspace_tool(spec_json)
    }

    fn model_with_long_line_path() -> Model {
        use crate::document::document::Document;
        use crate::geometry::element::{
            LayerElem, PathCommand, PathElem, Color, Stroke,
        };
        let pe = PathElem {
            d: vec![
                PathCommand::MoveTo { x: 0.0, y: 0.0 },
                PathCommand::LineTo { x: 100.0, y: 0.0 },
            ],
            fill: None,
            stroke: Some(Stroke::new(Color::BLACK, 1.0)),
            width_points: vec![],
            common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
            stroke_brush: None, stroke_brush_overrides: None, fill_rule: crate::geometry::element::FillRule::NonZero,
        };
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(Element::Path(pe))],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        Model::new(
            Document {
                layers: vec![layer],
                selected_layer: 0,
                selection: Vec::new(),
                ..Document::default()
            },
            None,
        )
    }

    #[test]
    fn path_eraser_parity_splits_open_path() {
        let Some(mut tool) = path_eraser_yaml_tool() else { return };
        let mut model = model_with_long_line_path();
        // Press in the middle of the line at (50, 0) — should split
        // the line into two sub-paths.
        tool.on_press(&mut model, 50.0, 0.0, false, false);
        tool.on_release(&mut model, 50.0, 0.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(
            children.len(),
            2,
            "single line should split into 2 sub-paths",
        );
        assert!(model.can_undo());
    }

    #[test]
    fn path_eraser_parity_miss_does_nothing() {
        let Some(mut tool) = path_eraser_yaml_tool() else { return };
        let mut model = model_with_long_line_path();
        // Press far from the line.
        tool.on_press(&mut model, 500.0, 500.0, false, false);
        tool.on_release(&mut model, 500.0, 500.0, false, false);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            1,
            "miss should not change the path count",
        );
    }

    #[test]
    fn path_eraser_drag_erases_on_move_not_only_on_press() {
        // The press misses the line and only the DRAG crosses it, so the
        // split can come from `on_mousemove` alone, which is gated on
        // `tool.path_eraser.erasing`. The handler sets it with a bare YAML
        // `true`; until #272 the shared runner read `set:` values with
        // `as_str()`, stored null, and the drag erased nothing.
        let mut tool = path_eraser_yaml_tool().expect("workspace.json declares path_eraser");
        let mut model = model_with_long_line_path();
        tool.on_press(&mut model, 50.0, -30.0, false, false);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            1,
            "control: the press alone must miss the line",
        );
        tool.on_move(&mut model, 50.0, 30.0, false, false, true);
        tool.on_release(&mut model, 50.0, 30.0, false, false);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            2,
            "a drag across the line must split it",
        );
    }

    // ── Smooth tool behavioral tests ──────────────────────────────

    fn smooth_yaml_tool() -> Option<YamlTool> {
        use std::fs;
        use std::path::PathBuf;
        let ws_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !ws_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&ws_path).ok()?;
        let ws: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let spec_json = ws.get("tools")?.get("smooth")?;
        YamlTool::from_workspace_tool(spec_json)
    }

    fn model_with_selected_zigzag_path() -> Model {
        use crate::document::document::{Document, ElementSelection};
        use crate::geometry::element::{
            Color, LayerElem, PathCommand, PathElem, Stroke,
        };
        let mut cmds = vec![PathCommand::MoveTo { x: 0.0, y: 0.0 }];
        for i in 1..=20 {
            let x = i as f64 * 5.0;
            let y = if i % 2 == 0 { 5.0 } else { -5.0 };
            cmds.push(PathCommand::LineTo { x, y });
        }
        let pe = PathElem {
            d: cmds,
            fill: None,
            stroke: Some(Stroke::new(Color::BLACK, 1.0)),
            width_points: vec![],
            common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
            stroke_brush: None, stroke_brush_overrides: None, fill_rule: crate::geometry::element::FillRule::NonZero,
        };
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(Element::Path(pe))],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        Model::new(
            Document {
                layers: vec![layer],
                selected_layer: 0,
                selection: vec![ElementSelection::all(vec![0, 0])],
                ..Document::default()
            },
            None,
        )
    }

    #[test]
    fn smooth_parity_reduces_commands_on_zigzag() {
        let Some(mut tool) = smooth_yaml_tool() else { return };
        let mut model = model_with_selected_zigzag_path();
        let original_len = {
            if let Element::Path(pe) =
                &*model.document().layers[0].children().unwrap()[0]
            {
                pe.d.len()
            } else {
                panic!("expected Path");
            }
        };
        // Smooth at the midpoint of the zigzag — radius 100 covers
        // the whole path.
        tool.on_press(&mut model, 50.0, 0.0, false, false);
        tool.on_release(&mut model, 50.0, 0.0, false, false);
        let new_len = {
            if let Element::Path(pe) =
                &*model.document().layers[0].children().unwrap()[0]
            {
                pe.d.len()
            } else {
                panic!("expected Path");
            }
        };
        assert!(
            new_len < original_len,
            "smooth should reduce command count on a zigzag (was {}, now {})",
            original_len, new_len,
        );
        assert!(model.can_undo());
    }

    #[test]
    fn smooth_drag_smooths_on_move_not_only_on_press() {
        // The press lands out of the brush's reach and only the DRAG reaches
        // the zigzag, so any smoothing comes from `on_mousemove`, which is
        // gated on `tool.smooth.smoothing`. The handler sets it with a bare
        // YAML `true`; until #272 the shared runner stored null for it, and
        // the drag smoothed nothing.
        let mut tool = smooth_yaml_tool().expect("workspace.json declares smooth");
        let mut model = model_with_selected_zigzag_path();
        let len = |m: &Model| match &*m.document().layers[0].children().unwrap()[0] {
            Element::Path(pe) => pe.d.len(),
            _ => panic!("expected Path"),
        };
        let original_len = len(&model);
        tool.on_press(&mut model, 500.0, 500.0, false, false);
        assert_eq!(len(&model), original_len, "control: the press alone must not reach the path");
        tool.on_move(&mut model, 50.0, 0.0, false, false, true);
        tool.on_release(&mut model, 50.0, 0.0, false, false);
        assert!(
            len(&model) < original_len,
            "a drag onto the zigzag must smooth it (was {}, now {})",
            original_len, len(&model),
        );
    }

    #[test]
    fn smooth_parity_only_affects_selected_paths() {
        use crate::document::document::Document;
        // Unselected zigzag — smooth should do nothing.
        let mut model = model_with_selected_zigzag_path();
        let mut doc = model.document().clone();
        doc.selection.clear();
        model.set_document_for_test(doc);
        let original_len = {
            if let Element::Path(pe) =
                &*model.document().layers[0].children().unwrap()[0]
            {
                pe.d.len()
            } else {
                panic!("expected Path");
            }
        };
        let Some(mut tool) = smooth_yaml_tool() else { return };
        tool.on_press(&mut model, 50.0, 0.0, false, false);
        tool.on_release(&mut model, 50.0, 0.0, false, false);
        let new_len = {
            if let Element::Path(pe) =
                &*model.document().layers[0].children().unwrap()[0]
            {
                pe.d.len()
            } else {
                panic!("expected Path");
            }
        };
        assert_eq!(new_len, original_len);
        let _ = Document::default(); // keep the import used
    }

    // ── Add Anchor Point tool behavioral tests ────────────────────

    fn add_anchor_yaml_tool() -> Option<YamlTool> {
        use std::fs;
        use std::path::PathBuf;
        let ws_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !ws_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&ws_path).ok()?;
        let ws: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let spec_json = ws.get("tools")?.get("add_anchor_point")?;
        YamlTool::from_workspace_tool(spec_json)
    }

    fn model_with_horizontal_line_path() -> Model {
        use crate::document::document::Document;
        use crate::geometry::element::{LayerElem, PathCommand, PathElem};
        let pe = PathElem {
            d: vec![
                PathCommand::MoveTo { x: 0.0, y: 0.0 },
                PathCommand::LineTo { x: 100.0, y: 0.0 },
            ],
            fill: None, stroke: None, width_points: vec![],
            common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
            stroke_brush: None, stroke_brush_overrides: None, fill_rule: crate::geometry::element::FillRule::NonZero,
        };
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(Element::Path(pe))],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        Model::new(
            Document {
                layers: vec![layer],
                selected_layer: 0,
                selection: Vec::new(),
                ..Document::default()
            },
            None,
        )
    }

    #[test]
    fn add_anchor_parity_click_on_line_inserts_midpoint() {
        use crate::geometry::element::{PathCommand, PathElem};
        let Some(mut tool) = add_anchor_yaml_tool() else { return };
        let mut model = model_with_horizontal_line_path();
        // Click at (50, 0) — exactly on the line at t=0.5.
        tool.on_press(&mut model, 50.0, 0.0, false, false);
        tool.on_release(&mut model, 50.0, 0.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        let pe: &PathElem = match &*children[0] {
            Element::Path(pe) => pe,
            _ => panic!("expected Path"),
        };
        // Should now have 3 commands: MoveTo, LineTo(mid), LineTo(end).
        assert_eq!(pe.d.len(), 3);
        if let PathCommand::LineTo { x, y } = pe.d[1] {
            assert!((x - 50.0).abs() < 0.01);
            assert!(y.abs() < 0.01);
        } else {
            panic!("expected inserted LineTo at midpoint");
        }
        assert!(model.can_undo());
    }

    #[test]
    fn add_anchor_parity_click_far_from_path_is_noop() {
        use crate::geometry::element::PathElem;
        let Some(mut tool) = add_anchor_yaml_tool() else { return };
        let mut model = model_with_horizontal_line_path();
        tool.on_press(&mut model, 500.0, 500.0, false, false);
        tool.on_release(&mut model, 500.0, 500.0, false, false);
        if let Element::Path(pe) = &*model.document().layers[0].children().unwrap()[0] {
            // Unchanged — still 2 commands.
            let pe: &PathElem = pe;
            assert_eq!(pe.d.len(), 2);
        }
        assert!(!model.can_undo());
    }

    #[test]
    fn add_anchor_parity_click_on_curve_splits_it() {
        use crate::geometry::element::{
            CommonProps, Element, LayerElem, PathCommand, PathElem,
        };
        use crate::document::document::Document;
        // Single cubic curve from (0,0) to (100,0) with symmetric handles.
        let pe = PathElem {
            d: vec![
                PathCommand::MoveTo { x: 0.0, y: 0.0 },
                PathCommand::CurveTo {
                    x1: 25.0, y1: 50.0,
                    x2: 75.0, y2: 50.0,
                    x: 100.0, y: 0.0,
                },
            ],
            fill: None, stroke: None, width_points: vec![],
            common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
            stroke_brush: None, stroke_brush_overrides: None, fill_rule: crate::geometry::element::FillRule::NonZero,
        };
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(Element::Path(pe))],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        let mut model = Model::new(
            Document {
                layers: vec![layer],
                selected_layer: 0,
                selection: Vec::new(),
                ..Document::default()
            },
            None,
        );
        let Some(mut tool) = add_anchor_yaml_tool() else { return };
        // Click near the curve's midpoint at t=0.5.
        let (mid_x, mid_y) =
            crate::geometry::path_ops::eval_cubic(
                0.0, 0.0, 25.0, 50.0, 75.0, 50.0, 100.0, 0.0, 0.5);
        tool.on_press(&mut model, mid_x, mid_y, false, false);
        tool.on_release(&mut model, mid_x, mid_y, false, false);
        let children = model.document().layers[0].children().unwrap();
        let pe: &PathElem = match &*children[0] {
            Element::Path(pe) => pe,
            _ => panic!("expected Path"),
        };
        // Should have MoveTo + 2 CurveTos (split into halves).
        assert_eq!(pe.d.len(), 3);
        assert!(matches!(pe.d[1], PathCommand::CurveTo { .. }));
        assert!(matches!(pe.d[2], PathCommand::CurveTo { .. }));
        // First CurveTo endpoint should be the mid-point.
        if let PathCommand::CurveTo { x, y, .. } = pe.d[1] {
            assert!((x - mid_x).abs() < 0.1);
            assert!((y - mid_y).abs() < 0.1);
        }
    }

    // ── Anchor Point tool behavioral tests ────────────────────────

    fn anchor_point_yaml_tool() -> Option<YamlTool> {
        use std::fs;
        use std::path::PathBuf;
        let ws_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !ws_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&ws_path).ok()?;
        let ws: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let spec_json = ws.get("tools")?.get("anchor_point")?;
        YamlTool::from_workspace_tool(spec_json)
    }

    fn model_with_smooth_three_anchor_path() -> Model {
        use crate::document::document::Document;
        use crate::geometry::element::{LayerElem, PathCommand, PathElem};
        let pe = PathElem {
            d: vec![
                PathCommand::MoveTo { x: 0.0, y: 0.0 },
                PathCommand::CurveTo {
                    x1: 10.0, y1: 20.0, x2: 40.0, y2: 20.0,
                    x: 50.0, y: 0.0,
                },
                PathCommand::CurveTo {
                    x1: 60.0, y1: -20.0, x2: 90.0, y2: -20.0,
                    x: 100.0, y: 0.0,
                },
            ],
            fill: None,
            stroke: None,
            width_points: vec![],
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
            stroke_brush: None,
            stroke_brush_overrides: None,
            fill_rule: crate::geometry::element::FillRule::NonZero,
        };
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(Element::Path(pe))],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        Model::new(
            Document {
                layers: vec![layer],
                selected_layer: 0,
                selection: Vec::new(),
                ..Document::default()
            },
            None,
        )
    }

    #[test]
    fn anchor_point_parity_click_smooth_makes_corner() {
        use crate::geometry::element::{is_smooth_point, PathElem};
        let Some(mut tool) = anchor_point_yaml_tool() else { return };
        let mut model = model_with_smooth_three_anchor_path();
        // Smooth anchor lives at (50, 0) — click without drag.
        tool.on_press(&mut model, 50.0, 0.0, false, false);
        tool.on_release(&mut model, 50.0, 0.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        let pe: &PathElem = match &*children[0] {
            Element::Path(pe) => pe,
            _ => panic!("expected Path"),
        };
        assert!(
            !is_smooth_point(&pe.d, 1),
            "click on smooth anchor should convert it to corner",
        );
        assert!(model.can_undo());
    }

    #[test]
    fn anchor_point_parity_drag_handle_moves_it() {
        use crate::geometry::element::{PathCommand, PathElem};
        let Some(mut tool) = anchor_point_yaml_tool() else { return };
        let mut model = model_with_smooth_three_anchor_path();
        // Outgoing handle of anchor 1 at (60, -20) — drag it by (+10, +5).
        tool.on_press(&mut model, 60.0, -20.0, false, false);
        tool.on_release(&mut model, 70.0, -15.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        let pe: &PathElem = match &*children[0] {
            Element::Path(pe) => pe,
            _ => panic!("expected Path"),
        };
        // x1 of cmd[2] (the outgoing handle of anchor 1) should now
        // be (70, -15); x2 of cmd[1] (the incoming handle of anchor 1)
        // should be UNCHANGED at (40, 20) — independent move.
        if let PathCommand::CurveTo { x1, y1, .. } = pe.d[2] {
            assert!((x1 - 70.0).abs() < 0.01);
            assert!((y1 - (-15.0)).abs() < 0.01);
        }
        if let PathCommand::CurveTo { x2, y2, .. } = pe.d[1] {
            assert!((x2 - 40.0).abs() < 0.01);
            assert!((y2 - 20.0).abs() < 0.01);
        }
    }

    #[test]
    fn anchor_point_parity_drag_corner_pulls_out_smooth_handles() {
        use crate::geometry::element::{
            is_smooth_point, LayerElem, PathCommand, PathElem,
        };
        use crate::document::document::Document;
        // Start with a CORNER anchor path (all LineTos).
        let pe = PathElem {
            d: vec![
                PathCommand::MoveTo { x: 0.0, y: 0.0 },
                PathCommand::LineTo { x: 50.0, y: 0.0 },
                PathCommand::LineTo { x: 100.0, y: 0.0 },
            ],
            fill: None, stroke: None, width_points: vec![],
            common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
            stroke_brush: None, stroke_brush_overrides: None, fill_rule: crate::geometry::element::FillRule::NonZero,
        };
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(Element::Path(pe))],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        let mut model = Model::new(
            Document {
                layers: vec![layer],
                selected_layer: 0,
                selection: Vec::new(),
                ..Document::default()
            },
            None,
        );
        let Some(mut tool) = anchor_point_yaml_tool() else { return };
        // Corner anchor at (50, 0). Press there, drag to (50, 30).
        tool.on_press(&mut model, 50.0, 0.0, false, false);
        tool.on_release(&mut model, 50.0, 30.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        let pe: &PathElem = match &*children[0] {
            Element::Path(pe) => pe,
            _ => panic!("expected Path"),
        };
        // Anchor 1 should now be smooth.
        assert!(is_smooth_point(&pe.d, 1));
    }

    #[test]
    fn anchor_point_parity_click_without_hit_is_noop() {
        let Some(mut tool) = anchor_point_yaml_tool() else { return };
        let mut model = model_with_smooth_three_anchor_path();
        tool.on_press(&mut model, 500.0, 500.0, false, false);
        tool.on_release(&mut model, 500.0, 500.0, false, false);
        assert!(!model.can_undo());
    }

    // ── Delete Anchor Point tool behavioral tests ────────────────

    use crate::geometry::element::{PathCommand, PathElem};

    fn delete_anchor_yaml_tool() -> Option<YamlTool> {
        use std::fs;
        use std::path::PathBuf;
        let ws_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !ws_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&ws_path).ok()?;
        let ws: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let spec_json = ws.get("tools")?.get("delete_anchor_point")?;
        YamlTool::from_workspace_tool(spec_json)
    }

    fn model_with_four_anchor_path() -> Model {
        use crate::document::document::Document;
        use crate::geometry::element::LayerElem;
        let pe = PathElem {
            d: vec![
                PathCommand::MoveTo { x: 0.0, y: 0.0 },
                PathCommand::CurveTo {
                    x1: 10.0, y1: 0.0, x2: 20.0, y2: 0.0,
                    x: 30.0, y: 0.0,
                },
                PathCommand::CurveTo {
                    x1: 40.0, y1: 0.0, x2: 50.0, y2: 0.0,
                    x: 60.0, y: 0.0,
                },
                PathCommand::CurveTo {
                    x1: 70.0, y1: 0.0, x2: 80.0, y2: 0.0,
                    x: 90.0, y: 0.0,
                },
            ],
            fill: None,
            stroke: None,
            width_points: vec![],
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
            stroke_brush: None,
            stroke_brush_overrides: None,
            fill_rule: crate::geometry::element::FillRule::NonZero,
        };
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(Element::Path(pe))],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        Model::new(
            Document {
                layers: vec![layer],
                selected_layer: 0,
                selection: Vec::new(),
                ..Document::default()
            },
            None,
        )
    }

    #[test]
    fn delete_anchor_parity_click_on_interior_removes_anchor() {
        let Some(mut tool) = delete_anchor_yaml_tool() else { return };
        let mut model = model_with_four_anchor_path();
        // Click on the anchor at (60, 0) — command index 2.
        tool.on_press(&mut model, 60.0, 0.0, false, false);
        tool.on_release(&mut model, 60.0, 0.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1, "path should still exist");
        if let Element::Path(pe) = &*children[0] {
            // Should go from 4 anchors to 3.
            assert_eq!(pe.d.len(), 3);
        } else {
            panic!("expected Path");
        }
        assert!(model.can_undo(), "delete should be undoable");
    }

    #[test]
    fn delete_anchor_parity_click_empty_is_noop() {
        let Some(mut tool) = delete_anchor_yaml_tool() else { return };
        let mut model = model_with_four_anchor_path();
        tool.on_press(&mut model, 500.0, 500.0, false, false);
        tool.on_release(&mut model, 500.0, 500.0, false, false);
        // Path unchanged, no undo snapshot.
        if let Element::Path(pe) = &*model.document().layers[0].children().unwrap()[0] {
            assert_eq!(pe.d.len(), 4);
        }
        assert!(!model.can_undo());
    }

    // ── Pen tool behavioral tests ──────────────────────────────────
    //
    // Native PenTool had no unit tests. These cover the externally-
    // observable outcomes: click-click-click creates a polyline,
    // click-drag creates a smooth curve, click-near-first closes,
    // double-click and Escape commit open.

    use crate::tools::tool::KeyMods;

    fn pen_yaml_tool() -> Option<YamlTool> {
        use std::fs;
        use std::path::PathBuf;
        let ws_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !ws_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&ws_path).ok()?;
        let ws: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let spec_json = ws.get("tools")?.get("pen")?;
        YamlTool::from_workspace_tool(spec_json)
    }

    /// G11 (STATUS-jas row 73), twin of Swift's `YamlToolIsolationProbeTests`:
    /// an isolation action DISPATCHED FROM A TOOL's `on_dblclick` reaches the
    /// document's stack (`Model::isolation_stack`), through
    /// `effects::ISOLATION_STACK`. The control (`zoom_in`, zoom.yaml's form)
    /// proves the handler ran, so a red here cannot be "on_dblclick never fired".
    #[test]
    fn a_tool_dispatched_isolation_action_reaches_the_models_stack() {
        let tool_with = |effect: serde_json::Value| YamlTool::from_workspace_tool(&serde_json::json!({
            "id": "g11_probe", "handlers": {"on_dblclick": [effect]}})).expect("probe spec");
        // `[0, 0]` must be a CONTAINER (row 211), so the fixture is Swift's
        // twin's shape: a layer holding a group holding a rect.
        let mut model = model_with_rect_inside_group();
        let before = model.zoom_level;
        tool_with(serde_json::json!({"dispatch": {"action": "zoom_in",
            "params": {"anchor_x": "event.x", "anchor_y": "event.y"}}}))
            .on_double_click(&mut model, 5.0, 5.0);
        assert!(model.zoom_level > before, "CONTROL: zoom_in from a tool left zoom {before} -> {}", model.zoom_level);
        tool_with(serde_json::json!({"dispatch": {"action": "enter_isolation_mode",
            "params": {"container_id": "'0.0'"}}}))
            .on_double_click(&mut model, 5.0, 5.0);
        assert_eq!(model.isolation_stack, vec![vec![0usize, 0]], "a tool-dispatched enter");
        tool_with(serde_json::json!({"dispatch": {"action": "exit_isolation_mode"}}))
            .on_double_click(&mut model, 5.0, 5.0);
        assert!(model.isolation_stack.is_empty(), "a tool-dispatched exit left {:?}", model.isolation_stack);
    }

    /// G11 (STATUS-jas row 73), twin of Swift's `YamlSelectionIsolationTests`:
    /// the SHIPPED selection tool on the shared hit-test fixture's document.
    /// Double-click a group enters isolation, inside it a click selects the
    /// group's child, double-click on empty canvas exits one level, a nested
    /// group stacks, a leaf enters nothing. ⚠️ DECLARED, NOT BUILT: the miss's
    /// zero-size marquee (`doc.select_in_rect`) is not yet scoped to isolation,
    /// so a click outside the root is asserted only to select nothing INSIDE it.
    #[test]
    fn g11_the_selection_tool_enters_and_exits_isolation_from_the_canvas() {
        let ws: serde_json::Value = serde_json::from_str(
            include_str!(concat!("../../../workspace/", "workspace.json"))).unwrap();
        let tool = || YamlTool::from_workspace_tool(&ws["tools"]["selection"]).expect("selection");
        let fx: serde_json::Value = serde_json::from_str(
            include_str!(concat!("../../../test_fixtures/", "layers/hit_test_root.json"))).unwrap();
        let fresh = || Model::new(crate::geometry::test_json::test_json_to_document(&fx["document"].to_string()), None);
        fn click(t: &mut YamlTool, m: &mut Model, x: f64, y: f64) {
            t.on_press(m, x, y, false, false);
            t.on_release(m, x, y, false, false);
        }
        fn dbl(t: &mut YamlTool, m: &mut Model, x: f64, y: f64) {
            click(t, m, x, y); click(t, m, x, y);
            t.on_double_click(m, x, y);
        }
        let sel = |m: &Model| { let mut p: Vec<Vec<usize>> = m.document().selection.iter().map(|e| e.path.clone()).collect(); p.sort(); p };

        let (mut t, mut m) = (tool(), fresh());
        dbl(&mut t, &mut m, 5.0, 5.0);
        assert_eq!(m.isolation_stack, vec![vec![0usize, 0]], "double-click on G enters it");
        click(&mut t, &mut m, 25.0, 5.0);
        assert_eq!(sel(&m), vec![vec![0usize, 0, 1]], "inside isolation a click selects the group's child");
        click(&mut t, &mut m, 45.0, 5.0);
        assert!(!sel(&m).iter().any(|p| p.starts_with(&[0, 0])), "a click outside selects nothing inside it: {:?}", sel(&m));
        dbl(&mut t, &mut m, 15.0, 50.0);
        assert!(m.isolation_stack.is_empty(), "empty canvas exits: {:?}", m.isolation_stack);
        click(&mut t, &mut m, 25.0, 5.0);
        assert_eq!(sel(&m), vec![vec![0usize, 0]], "after exit a click selects the group again");

        let (mut t, mut m) = (tool(), fresh());
        dbl(&mut t, &mut m, 45.0, 5.0);
        assert!(m.isolation_stack.is_empty(), "a leaf enters nothing");
        dbl(&mut t, &mut m, 105.0, 5.0);
        assert_eq!(m.isolation_stack, vec![vec![0usize, 2]], "the transformed group enters");
        dbl(&mut t, &mut m, 105.0, 5.0);
        assert_eq!(m.isolation_stack, vec![vec![0usize, 2], vec![0, 2, 0]], "a nested group stacks");
        dbl(&mut t, &mut m, 150.0, 50.0);
        assert_eq!(m.isolation_stack, vec![vec![0usize, 2]], "empty canvas exits ONE level");
    }

    #[test]
    fn pen_parity_three_clicks_then_double_click_creates_polyline() {
        use crate::geometry::element::PathCommand;
        let Some(mut tool) = pen_yaml_tool() else { return };
        let mut model = empty_layer_model();
        // Click, click, click — each mouseup lands mode=placing and
        // leaves the anchor in the buffer. Handles stay at anchor
        // position (corner anchors).
        tool.on_press(&mut model, 10.0, 10.0, false, false);
        tool.on_release(&mut model, 10.0, 10.0, false, false);
        tool.on_press(&mut model, 50.0, 10.0, false, false);
        tool.on_release(&mut model, 50.0, 10.0, false, false);
        tool.on_press(&mut model, 50.0, 50.0, false, false);
        tool.on_release(&mut model, 50.0, 50.0, false, false);
        // Double-click (the second press pushed a fourth anchor; the
        // dblclick handler pops it, leaving 3 anchors).
        tool.on_press(&mut model, 50.0, 50.0, false, false);
        tool.on_release(&mut model, 50.0, 50.0, false, false);
        tool.on_double_click(&mut model, 50.0, 50.0);

        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        if let Element::Path(pe) = &*children[0] {
            // MoveTo + 2 CurveTos (3 anchors -> 2 segments). No
            // ClosePath because dblclick commits open.
            assert_eq!(pe.d.len(), 3);
            assert!(matches!(pe.d[0], PathCommand::MoveTo { x: 10.0, y: 10.0 }));
            assert!(matches!(pe.d[1], PathCommand::CurveTo { .. }));
            assert!(matches!(pe.d[2], PathCommand::CurveTo { .. }));
            assert!(!matches!(pe.d.last().unwrap(), PathCommand::ClosePath));
        } else {
            panic!("expected Path");
        }
    }

    #[test]
    fn pen_parity_click_drag_sets_out_handle() {
        use crate::geometry::element::PathCommand;
        let Some(mut tool) = pen_yaml_tool() else { return };
        let mut model = empty_layer_model();
        // First anchor: click + drag out to (60, 10). on_mousemove
        // sets the handle; first anchor's out = (60, 10), in mirrors
        // to (-40, 10).
        tool.on_press(&mut model, 10.0, 10.0, false, false);
        tool.on_move(&mut model, 60.0, 10.0, false, false, true);
        tool.on_release(&mut model, 60.0, 10.0, false, false);
        // Second anchor: plain click at (50, 50).
        tool.on_press(&mut model, 50.0, 50.0, false, false);
        tool.on_release(&mut model, 50.0, 50.0, false, false);
        // Escape commits open — testing the on_keydown path too.
        tool.on_key_event(&mut model, "Escape", KeyMods::default());

        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        if let Element::Path(pe) = &*children[0] {
            // d[0] = MoveTo(10,10); d[1] = CurveTo(prev_out=(60,10),
            // curr_in=(50,50), curr=(50,50)) because second anchor
            // is a corner.
            assert_eq!(pe.d.len(), 2);
            if let PathCommand::CurveTo { x1, y1, x, y, .. } = pe.d[1] {
                assert_eq!(x1, 60.0, "prev anchor out-handle x");
                assert_eq!(y1, 10.0, "prev anchor out-handle y");
                assert_eq!(x, 50.0);
                assert_eq!(y, 50.0);
            } else {
                panic!("expected CurveTo");
            }
        }
    }

    #[test]
    fn pen_parity_click_near_first_closes() {
        use crate::geometry::element::PathCommand;
        let Some(mut tool) = pen_yaml_tool() else { return };
        let mut model = empty_layer_model();
        // Three corner anchors.
        tool.on_press(&mut model, 10.0, 10.0, false, false);
        tool.on_release(&mut model, 10.0, 10.0, false, false);
        tool.on_press(&mut model, 50.0, 10.0, false, false);
        tool.on_release(&mut model, 50.0, 10.0, false, false);
        tool.on_press(&mut model, 50.0, 50.0, false, false);
        tool.on_release(&mut model, 50.0, 50.0, false, false);
        // Fourth click within 8 px of the first anchor (10, 10).
        tool.on_press(&mut model, 11.0, 11.0, false, false);
        tool.on_release(&mut model, 11.0, 11.0, false, false);

        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1, "should commit on close-click");
        if let Element::Path(pe) = &*children[0] {
            // Should end with ClosePath.
            assert!(matches!(
                pe.d.last().unwrap(),
                PathCommand::ClosePath,
            ));
        }
    }

    #[test]
    fn pen_parity_escape_via_on_key_commits() {
        // Regression guard for workspace::keyboard's Escape/Enter
        // path — it calls tool.on_key(), NOT tool.on_key_event().
        // A YamlTool that only overrode on_key_event would miss
        // Escape entirely (dx serve bug surfaced this).
        use crate::geometry::element::PathCommand;
        let Some(mut tool) = pen_yaml_tool() else { return };
        let mut model = empty_layer_model();
        tool.on_press(&mut model, 10.0, 10.0, false, false);
        tool.on_release(&mut model, 10.0, 10.0, false, false);
        tool.on_press(&mut model, 50.0, 50.0, false, false);
        tool.on_release(&mut model, 50.0, 50.0, false, false);
        // Using on_key (NOT on_key_event) — the shell's actual call path.
        tool.on_key(&mut model, "Escape");

        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        if let Element::Path(pe) = &*children[0] {
            assert!(matches!(pe.d[0], PathCommand::MoveTo { .. }));
            assert!(!matches!(pe.d.last().unwrap(), PathCommand::ClosePath));
        }
    }

    #[test]
    fn pen_parity_escape_without_enough_anchors_discards() {
        let Some(mut tool) = pen_yaml_tool() else { return };
        let mut model = empty_layer_model();
        // One anchor — not enough to make a path.
        tool.on_press(&mut model, 10.0, 10.0, false, false);
        tool.on_release(&mut model, 10.0, 10.0, false, false);
        tool.on_key_event(&mut model, "Escape", KeyMods::default());
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            0,
            "single anchor should not produce a path",
        );
    }

    // ── Pencil tool behavioral tests ───────────────────────────────

    fn pencil_yaml_tool() -> Option<YamlTool> {
        use std::fs;
        use std::path::PathBuf;
        let ws_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !ws_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&ws_path).ok()?;
        let ws: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let spec_json = ws.get("tools")?.get("pencil")?;
        YamlTool::from_workspace_tool(spec_json)
    }

    #[test]
    fn pencil_parity_freehand_draw_creates_path() {
        use crate::geometry::element::PathCommand;
        let Some(mut tool) = pencil_yaml_tool() else { return };
        let mut model = empty_layer_model();
        tool.on_press(&mut model, 0.0, 0.0, false, false);
        for i in 1..=20 {
            let x = i as f64 * 5.0;
            let y = (i as f64 * 0.1).sin() * 20.0;
            tool.on_move(&mut model, x, y, false, false, true);
        }
        tool.on_release(&mut model, 100.0, 0.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        match &*children[0] {
            Element::Path(pe) => {
                assert!(
                    pe.d.len() >= 2,
                    "path should have MoveTo + at least one CurveTo",
                );
                assert!(matches!(pe.d[0], PathCommand::MoveTo { .. }));
                for cmd in &pe.d[1..] {
                    assert!(matches!(cmd, PathCommand::CurveTo { .. }));
                }
            }
            _ => panic!("expected Path element"),
        }
    }

    #[test]
    fn pencil_parity_click_without_drag_creates_degenerate_path() {
        let Some(mut tool) = pencil_yaml_tool() else { return };
        let mut model = empty_layer_model();
        // Press + release at same point — on_release pushes the final
        // point, giving the buffer 2 identical points. fit_curve
        // returns 1 degenerate segment, which still lands a Path.
        tool.on_press(&mut model, 10.0, 20.0, false, false);
        tool.on_release(&mut model, 10.0, 20.0, false, false);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            1,
        );
    }

    #[test]
    fn pencil_parity_path_uses_model_defaults() {
        let Some(mut tool) = pencil_yaml_tool() else { return };
        let mut model = empty_layer_model();
        tool.on_press(&mut model, 0.0, 0.0, false, false);
        tool.on_move(&mut model, 50.0, 50.0, false, false, true);
        tool.on_release(&mut model, 100.0, 0.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        if let Element::Path(pe) = &*children[0] {
            assert!(pe.stroke.is_some(), "pencil path should have a stroke");
            assert!(pe.fill.is_none(), "pencil path should have no fill");
        } else {
            panic!("expected Path element");
        }
    }

    #[test]
    fn pencil_parity_release_without_press_is_noop() {
        let Some(mut tool) = pencil_yaml_tool() else { return };
        let mut model = empty_layer_model();
        tool.on_release(&mut model, 50.0, 60.0, false, false);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            0,
        );
    }

    #[test]
    fn pencil_parity_path_starts_at_press_point() {
        use crate::geometry::element::PathCommand;
        let Some(mut tool) = pencil_yaml_tool() else { return };
        let mut model = empty_layer_model();
        tool.on_press(&mut model, 15.0, 25.0, false, false);
        tool.on_move(&mut model, 50.0, 50.0, false, false, true);
        tool.on_release(&mut model, 100.0, 0.0, false, false);
        if let Element::Path(pe) =
            &*model.document().layers[0].children().unwrap()[0]
        {
            if let PathCommand::MoveTo { x, y } = pe.d[0] {
                assert_eq!(x, 15.0);
                assert_eq!(y, 25.0);
            } else {
                panic!("first command should be MoveTo");
            }
        }
    }

    #[test]
    fn pencil_parity_escape_during_drag_cancels() {
        // PNC-052/202: Escape mid-drag flips mode to idle, so the
        // on_mouseup commit branch (guarded by mode == 'drawing') is
        // skipped — no Path lands and the document is unchanged. The
        // Escape arrives via on_key_event (the same key entry the
        // canvas shell dispatches for a non-capturing tool, as in the
        // pen Escape tests). Non-vacuous: a broken Esc-cancel would
        // leave mode == 'drawing', commit a path, and fail the count.
        let Some(mut tool) = pencil_yaml_tool() else { return };
        let mut model = empty_layer_model();
        tool.on_press(&mut model, 10.0, 10.0, false, false);
        tool.on_move(&mut model, 50.0, 50.0, false, false, true);
        tool.on_key_event(&mut model, "Escape", KeyMods::default());
        tool.on_release(&mut model, 100.0, 100.0, false, false);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            0,
            "Esc during drag cancels — no path committed",
        );
    }

    #[test]
    fn pencil_parity_undo_redo_round_trips_path() {
        // PNC-053/203: a freehand drag commits exactly one Path. The
        // on_mousedown doc.snapshot pushed the empty document onto the
        // undo stack, so undo restores zero children and redo restores
        // the path. Non-vacuous: a broken undo/redo would land on the
        // wrong child count at some step.
        let Some(mut tool) = pencil_yaml_tool() else { return };
        let mut model = empty_layer_model();
        tool.on_press(&mut model, 10.0, 10.0, false, false);
        tool.on_move(&mut model, 50.0, 50.0, false, false, true);
        tool.on_release(&mut model, 100.0, 100.0, false, false);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            1,
            "drag commits exactly one Path",
        );
        model.undo();
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            0,
            "undo removes the pencil path",
        );
        model.redo();
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            1,
            "redo restores the pencil path",
        );
    }

    // ── Blob Brush tool gesture-seam tests ─────────────────────────
    //
    // Drive the production blob_brush tool (loaded from the bundle)
    // through on_press / on_move / on_release / on_key_event and assert
    // the committed Path. These complement the effect/primitive unit
    // tests in interpreter/effects.rs (which call commit_painting /
    // commit_erasing directly with a PRE-SEEDED buffer): the seam tests
    // exercise the FULL gesture pipeline — mode latching on press
    // (Alt → erasing), arc-length dab accumulation via
    // doc.blob_brush.sweep_sample on each move, and the commit on
    // release. See transcripts/BLOB_BRUSH_TOOL_TESTS.md.

    fn blob_brush_yaml_tool() -> Option<YamlTool> {
        use std::fs;
        use std::path::PathBuf;
        let ws_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !ws_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&ws_path).ok()?;
        let ws: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let spec_json = ws.get("tools")?.get("blob_brush")?;
        YamlTool::from_workspace_tool(spec_json)
    }

    /// Seed the app-level `state.blob_brush_*` + `state.fill_color` that
    /// the commit reads (tip shape, fill, fidelity, merge filter). The
    /// YamlTool store is self-contained, so these app-level values must
    /// be seeded directly — they are NOT part of the tool's own state
    /// defaults (mode / hover / alt_held). Mirrors the
    /// `blob_brush_state_defaults` helper in interpreter/effects.rs.
    fn seed_blob_brush_app_state(tool: &mut YamlTool) {
        // Route the app-level state through the PRODUCTION bridge
        // (sync_global_state) rather than poking tool.store directly —
        // so these seam tests exercise the same path the canvas uses in
        // app.rs. fill_color=#ff0000 proves the bridge delivers the live
        // document fill to the commit (the hollow-blob regression guard);
        // the blob_brush_* values pin the tip shape. Before the bridge
        // existed, the blob committed fill=None (hollow) in the live app.
        let mut state = serde_json::Map::new();
        state.insert("fill_color".into(), serde_json::json!("#ff0000"));
        state.insert("blob_brush_size".into(), serde_json::json!(10.0));
        state.insert("blob_brush_angle".into(), serde_json::json!(0.0));
        state.insert("blob_brush_roundness".into(), serde_json::json!(100.0));
        state.insert("blob_brush_fidelity".into(), serde_json::json!(1.0));
        state.insert(
            "blob_brush_merge_only_with_selection".into(),
            serde_json::json!(false),
        );
        state.insert("blob_brush_keep_selected".into(), serde_json::json!(false));
        tool.sync_global_state(&state);
    }

    /// Drive a left-to-right paint (or erase, when `alt` is true) sweep
    /// along y=0 from x0 to x1 with a dab every 10pt — enough arc-length
    /// for sweep_sample to push a dab on each move (tip size 10 →
    /// ½ min-dimension = 5pt threshold). press latches the mode (Alt →
    /// erasing), release commits.
    fn blob_brush_sweep(
        tool: &mut YamlTool,
        model: &mut Model,
        x0: f64,
        x1: f64,
        alt: bool,
    ) {
        tool.on_press(model, x0, 0.0, false, alt);
        let mut x = x0 + 10.0;
        while x < x1 {
            tool.on_move(model, x, 0.0, false, alt, true);
            x += 10.0;
        }
        tool.on_release(model, x1, 0.0, false, alt);
    }

    /// Single-layer model holding one filled square spanning
    /// (x0,y0)-(x1,y1). When `blob_origin` is true the square carries
    /// jas:tool-origin="blob_brush" (an erase target); otherwise it has
    /// no tool-origin (an erase bystander).
    fn model_with_square(
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        blob_origin: bool,
    ) -> Model {
        use crate::document::document::Document;
        use crate::geometry::element::{
            Color, Fill, FillRule, LayerElem, PathCommand, PathElem,
        };
        let mut common = CommonProps::default();
        if blob_origin {
            common.tool_origin = Some("blob_brush".to_string());
        }
        let square = Element::Path(PathElem {
            d: vec![
                PathCommand::MoveTo { x: x0, y: y0 },
                PathCommand::LineTo { x: x1, y: y0 },
                PathCommand::LineTo { x: x1, y: y1 },
                PathCommand::LineTo { x: x0, y: y1 },
                PathCommand::ClosePath,
            ],
            fill: Some(Fill::new(Color::from_hex("#ff0000").unwrap())),
            stroke: None,
            width_points: Vec::new(),
            common,
            fill_gradient: None,
            stroke_gradient: None,
            stroke_brush: None,
            stroke_brush_overrides: None,
            fill_rule: FillRule::NonZero,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(square)],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps {
                name: Some("L".to_string()),
                ..Default::default()
            },
            color: None, prints: true,
        });
        Model::new(
            Document {
                layers: vec![layer],
                selected_layer: 0,
                selection: Vec::new(),
                ..Document::default()
            },
            None,
        )
    }

    #[test]
    fn blob_brush_parity_paint_commits_tagged_path() {
        // BB-010/011: a paint gesture commits exactly one Path tagged
        // jas:tool-origin="blob_brush", fill-only (no stroke). The tip
        // is swept along the drag and unioned into one closed region.
        let Some(mut tool) = blob_brush_yaml_tool() else { return };
        seed_blob_brush_app_state(&mut tool);
        let mut model = empty_layer_model();
        blob_brush_sweep(&mut tool, &mut model, 0.0, 50.0, false);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1, "paint commits exactly one Path");
        match &*children[0] {
            Element::Path(pe) => {
                assert_eq!(
                    pe.common.tool_origin.as_deref(),
                    Some("blob_brush"),
                    "committed path carries jas:tool-origin=blob_brush",
                );
                assert!(pe.fill.is_some(), "blob path is filled");
                assert!(pe.stroke.is_none(), "blob path has no stroke");
                assert!(
                    pe.d.len() >= 3,
                    "closed swept region: MoveTo + LineTos + ClosePath",
                );
            }
            _ => panic!("expected Path element"),
        }
    }

    #[test]
    fn blob_brush_parity_undo_redo_round_trips() {
        // BB-016: on_mousedown's doc.snapshot checkpoints the empty doc;
        // undo restores zero children, redo restores the blob.
        let Some(mut tool) = blob_brush_yaml_tool() else { return };
        seed_blob_brush_app_state(&mut tool);
        let mut model = empty_layer_model();
        blob_brush_sweep(&mut tool, &mut model, 0.0, 50.0, false);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            1,
        );
        model.undo();
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            0,
            "undo removes the blob",
        );
        model.redo();
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            1,
            "redo restores the blob",
        );
    }

    #[test]
    fn blob_brush_parity_escape_during_drag_cancels() {
        // BB-004: Escape mid-drag flips mode to idle (on_keydown), so
        // on_mouseup's painting commit branch (guarded by mode ==
        // 'painting') is skipped — nothing lands. Escape arrives via
        // on_key_event, the non-capturing-tool shell entry.
        let Some(mut tool) = blob_brush_yaml_tool() else { return };
        seed_blob_brush_app_state(&mut tool);
        let mut model = empty_layer_model();
        tool.on_press(&mut model, 0.0, 0.0, false, false);
        tool.on_move(&mut model, 20.0, 0.0, false, false, true);
        tool.on_move(&mut model, 40.0, 0.0, false, false, true);
        tool.on_key_event(&mut model, "Escape", KeyMods::default());
        tool.on_release(&mut model, 50.0, 0.0, false, false);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            0,
            "Esc during drag cancels — no blob committed",
        );
    }

    #[test]
    fn blob_brush_leaves_a_locked_layer_alone_when_the_mask_takes_nothing() {
        // There is no mask that is a container, so the blob goes into the
        // active layer, and that is asked.
        let Some(mut tool) = blob_brush_yaml_tool() else { return };
        seed_blob_brush_app_state(&mut tool);
        for locked in [true, false] {
            let mut model = empty_layer_model();
            let mut doc = model.document().clone();
            doc.layers[0].common_mut().locked = locked;
            model.set_document_for_test(doc);
            model.editing_target = crate::document::model::EditingTarget::Mask(vec![0, 0]);
            blob_brush_sweep(&mut tool, &mut model, 0.0, 50.0, false);
            assert_eq!(
                model.document().layers[0].children().unwrap().len(), usize::from(!locked), "locked: {locked}");
            assert_eq!(model.can_undo(), !locked);
            tool.on_press(&mut model, 0.0, 50.0, false, false);
            assert_eq!(tool.tool_state("mode"), if locked { "idle" } else { "painting" });
            tool.on_release(&mut model, 0.0, 50.0, false, false);
        }
    }

    #[test]
    fn blob_brush_parity_alt_erase_removes_covered_blob() {
        // BB-100/101: Alt-at-press latches erasing mode; the swept
        // region boolean-subtracts from overlapping blob-brush elements.
        // A small blob square fully inside the sweep is deleted.
        let Some(mut tool) = blob_brush_yaml_tool() else { return };
        seed_blob_brush_app_state(&mut tool);
        // Square (23,-1)-(27,1): fully inside a 0..50 sweep, 10pt tip.
        let mut model = model_with_square(23.0, -1.0, 27.0, 1.0, true);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            1,
        );
        blob_brush_sweep(&mut tool, &mut model, 0.0, 50.0, true); // alt = erase
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            0,
            "Alt-erase deletes a fully-covered blob-brush element",
        );
    }

    #[test]
    fn blob_brush_parity_alt_erase_leaves_non_blob() {
        // BB-104: erase only subtracts from elements tagged
        // jas:tool-origin="blob_brush". A bystander square without that
        // tag is left untouched even when fully under the sweep.
        let Some(mut tool) = blob_brush_yaml_tool() else { return };
        seed_blob_brush_app_state(&mut tool);
        let mut model = model_with_square(23.0, -1.0, 27.0, 1.0, false); // no origin
        blob_brush_sweep(&mut tool, &mut model, 0.0, 50.0, true); // alt = erase
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(
            children.len(),
            1,
            "erase must not touch non-blob-brush elements",
        );
        match &*children[0] {
            Element::Path(pe) => {
                assert!(pe.common.tool_origin.is_none())
            }
            _ => panic!("expected the untouched Path"),
        }
    }

    #[test]
    fn blob_brush_parity_overlapping_same_fill_merges() {
        // BB-070: a second paint overlapping an existing blob-brush
        // element of the same fill is unioned into it — the layer still
        // holds exactly one Path, not two.
        let Some(mut tool) = blob_brush_yaml_tool() else { return };
        seed_blob_brush_app_state(&mut tool);
        let mut model = empty_layer_model();
        blob_brush_sweep(&mut tool, &mut model, 0.0, 50.0, false);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            1,
        );
        // Second stroke (25..75) overlaps the first (0..50).
        blob_brush_sweep(&mut tool, &mut model, 25.0, 75.0, false);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            1,
            "overlapping same-fill paint merges into one Path",
        );
    }

    // ── Paintbrush tool gesture-seam tests ─────────────────────────
    //
    // Drive the production paintbrush tool through on_press/on_move/
    // on_release, seeding app-level state through the bridge
    // (sync_global_state) exactly as the canvas does. These complement
    // the effect unit tests (add_path_from_buffer extensions +
    // edit_start/commit, which seed a pre-built buffer) by exercising
    // the FULL gesture pipeline AND the app-state bridge: fidelity ->
    // fit_error (smoothing) and fill_new_strokes -> fill both arrive
    // only via the bridge. See PAINTBRUSH_TOOL_TESTS.md.

    fn paintbrush_yaml_tool() -> Option<YamlTool> {
        use std::fs;
        use std::path::PathBuf;
        let ws_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !ws_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&ws_path).ok()?;
        let ws: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let spec_json = ws.get("tools")?.get("paintbrush")?;
        YamlTool::from_workspace_tool(spec_json)
    }

    /// Seed the app-level state the paintbrush commit reads, through the
    /// production bridge. fidelity=3 -> fit_error 5.0 (a smoothed fit);
    /// pass `fill_new` to exercise fill_new_strokes + fill_color.
    fn seed_paintbrush_app_state(tool: &mut YamlTool, fill_new: bool) {
        let mut state = serde_json::Map::new();
        state.insert("fill_color".into(), serde_json::json!("#ff0000"));
        state.insert("paintbrush_fidelity".into(), serde_json::json!(3));
        state.insert(
            "paintbrush_fill_new_strokes".into(),
            serde_json::json!(fill_new),
        );
        state.insert("paintbrush_edit_within".into(), serde_json::json!(12));
        state.insert(
            "paintbrush_edit_selected_paths".into(),
            serde_json::json!(true),
        );
        state.insert("paintbrush_keep_selected".into(), serde_json::json!(true));
        tool.sync_global_state(&state);
    }

    /// Drive a multi-point paintbrush zigzag: press -> moves -> release.
    fn paintbrush_stroke(tool: &mut YamlTool, model: &mut Model) {
        tool.on_press(model, 40.0, 60.0, false, false);
        tool.on_move(model, 60.0, 40.0, false, false, true);
        tool.on_move(model, 80.0, 60.0, false, false, true);
        tool.on_move(model, 100.0, 40.0, false, false, true);
        tool.on_release(model, 120.0, 60.0, false, false);
    }

    #[test]
    fn paintbrush_alt_press_on_a_locked_layer_begins_no_stroke() {
        // With no selected path to redraw there, Alt would begin a new stroke,
        // which the layer refuses: no outline follows the pointer.
        let Some(mut tool) = paintbrush_yaml_tool() else { return };
        seed_paintbrush_app_state(&mut tool, false);
        for (locked, mode) in [(true, "idle"), (false, "drawing")] {
            let mut model = empty_layer_model();
            let mut doc = model.document().clone();
            doc.layers[0].common_mut().locked = locked;
            model.set_document_for_test(doc);
            tool.on_press(&mut model, 40.0, 60.0, false, true);
            assert_eq!(tool.tool_state("mode"), mode, "locked: {locked}");
            tool.on_release(&mut model, 40.0, 60.0, false, true);
            assert!(!model.can_undo() || !locked);
        }
    }

    #[test]
    fn paintbrush_parity_paint_commits_smoothed_stroke() {
        use crate::geometry::element::PathCommand;
        let Some(mut tool) = paintbrush_yaml_tool() else { return };
        seed_paintbrush_app_state(&mut tool, false);
        let mut model = empty_layer_model();
        paintbrush_stroke(&mut tool, &mut model);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1, "paint commits one Path");
        match &*children[0] {
            Element::Path(pe) => {
                assert!(pe.stroke.is_some(), "paintbrush path has a stroke");
                // fidelity=3 -> fit_error 5.0 (via the bridge): a SMOOTHED
                // fit (MoveTo + CurveTos), not the degenerate fit_error=0
                // over-fit that a null fidelity would produce.
                assert!(matches!(pe.d[0], PathCommand::MoveTo { .. }));
                assert!(
                    pe.d.len() >= 2
                        && pe.d[1..]
                            .iter()
                            .all(|c| matches!(c, PathCommand::CurveTo { .. })),
                    "smoothed: MoveTo + CurveTo(s)",
                );
            }
            _ => panic!("expected Path"),
        }
    }

    #[test]
    fn paintbrush_parity_fill_new_strokes_fills_via_bridge() {
        // The fill (red) reaches the commit ONLY through the app-state
        // bridge (fill_color), gated by fill_new_strokes=true. Before the
        // bridge the live tool dropped it (fill_new_strokes -> null ->
        // false). This is the paintbrush analogue of the blob fill bug.
        let Some(mut tool) = paintbrush_yaml_tool() else { return };
        seed_paintbrush_app_state(&mut tool, true);
        let mut model = empty_layer_model();
        paintbrush_stroke(&mut tool, &mut model);
        match &*model.document().layers[0].children().unwrap()[0] {
            Element::Path(pe) => {
                assert!(pe.fill.is_some(), "fill_new_strokes=true fills the path")
            }
            _ => panic!("expected Path"),
        }
    }

    #[test]
    fn paintbrush_parity_no_fill_when_option_off() {
        // fill_new_strokes=false (default) -> open freehand stroke, no fill.
        let Some(mut tool) = paintbrush_yaml_tool() else { return };
        seed_paintbrush_app_state(&mut tool, false);
        let mut model = empty_layer_model();
        paintbrush_stroke(&mut tool, &mut model);
        match &*model.document().layers[0].children().unwrap()[0] {
            Element::Path(pe) => {
                assert!(pe.fill.is_none(), "no fill when fill_new_strokes is off")
            }
            _ => panic!("expected Path"),
        }
    }

    #[test]
    fn paintbrush_parity_undo_redo_round_trips() {
        let Some(mut tool) = paintbrush_yaml_tool() else { return };
        seed_paintbrush_app_state(&mut tool, false);
        let mut model = empty_layer_model();
        paintbrush_stroke(&mut tool, &mut model);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            1,
        );
        model.undo();
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            0,
            "undo removes the stroke",
        );
        model.redo();
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            1,
            "redo restores it",
        );
    }

    #[test]
    fn paintbrush_parity_escape_during_drag_cancels() {
        // Esc mid-drag flips mode to idle (on_keydown), so the on_mouseup
        // drawing-commit branch (guarded by mode == 'drawing') is skipped.
        let Some(mut tool) = paintbrush_yaml_tool() else { return };
        seed_paintbrush_app_state(&mut tool, false);
        let mut model = empty_layer_model();
        tool.on_press(&mut model, 40.0, 60.0, false, false);
        tool.on_move(&mut model, 60.0, 40.0, false, false, true);
        tool.on_key_event(&mut model, "Escape", KeyMods::default());
        tool.on_release(&mut model, 80.0, 60.0, false, false);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            0,
            "Esc during drag cancels — no stroke committed",
        );
    }

    // ── Lasso tool behavioral tests ────────────────────────────────

    fn lasso_yaml_tool() -> Option<YamlTool> {
        use std::fs;
        use std::path::PathBuf;
        let ws_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !ws_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&ws_path).ok()?;
        let ws: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let spec_json = ws.get("tools")?.get("lasso")?;
        YamlTool::from_workspace_tool(spec_json)
    }

    fn selection_parity_model_for_lasso() -> Model {
        // Single rect at (50, 50, 20, 20). Matches the fixture the
        // deleted lasso_tool.rs tests used.
        model_with_rect_at(50.0, 50.0, 20.0, 20.0)
    }

    #[test]
    fn lasso_parity_lasso_select() {
        let Some(mut tool) = lasso_yaml_tool() else { return };
        let mut model = selection_parity_model_for_lasso();
        // Polygon enclosing the rect.
        tool.on_press(&mut model, 40.0, 40.0, false, false);
        tool.on_move(&mut model, 80.0, 40.0, false, false, true);
        tool.on_move(&mut model, 80.0, 80.0, false, false, true);
        tool.on_move(&mut model, 40.0, 80.0, false, false, true);
        tool.on_release(&mut model, 40.0, 80.0, false, false);
        assert!(!model.document().selection.is_empty());
    }

    #[test]
    fn lasso_parity_lasso_miss() {
        let Some(mut tool) = lasso_yaml_tool() else { return };
        let mut model = selection_parity_model_for_lasso();
        // Polygon nowhere near the rect.
        tool.on_press(&mut model, 0.0, 0.0, false, false);
        tool.on_move(&mut model, 10.0, 0.0, false, false, true);
        tool.on_move(&mut model, 10.0, 10.0, false, false, true);
        tool.on_move(&mut model, 0.0, 10.0, false, false, true);
        tool.on_release(&mut model, 0.0, 10.0, false, false);
        assert!(model.document().selection.is_empty());
    }

    #[test]
    fn lasso_parity_click_without_drag_clears() {
        let Some(mut tool) = lasso_yaml_tool() else { return };
        let mut model = selection_parity_model_for_lasso();
        Controller::select_element(&mut model, &vec![0, 0]);
        assert!(!model.document().selection.is_empty());
        // Press + release at same point, no shift — buffer has 1 point,
        // fewer than 3 → falls into "clear selection" branch.
        tool.on_press(&mut model, 5.0, 5.0, false, false);
        tool.on_release(&mut model, 5.0, 5.0, false, false);
        assert!(model.document().selection.is_empty());
    }

    #[test]
    fn lasso_parity_click_without_drag_shift_preserves() {
        let Some(mut tool) = lasso_yaml_tool() else { return };
        let mut model = selection_parity_model_for_lasso();
        Controller::select_element(&mut model, &vec![0, 0]);
        // Shift+click without drag — shift_held captured at press,
        // the "clear selection" else-branch is guarded by not
        // shift_held so nothing happens.
        tool.on_press(&mut model, 5.0, 5.0, true, false);
        tool.on_release(&mut model, 5.0, 5.0, true, false);
        assert!(!model.document().selection.is_empty());
    }

    #[test]
    fn lasso_parity_state_transitions() {
        let Some(mut tool) = lasso_yaml_tool() else { return };
        let mut model = selection_parity_model_for_lasso();
        assert_eq!(tool.tool_state("mode"), &serde_json::json!("idle"));
        tool.on_press(&mut model, 10.0, 10.0, false, false);
        assert_eq!(tool.tool_state("mode"), &serde_json::json!("drawing"));
        tool.on_release(&mut model, 10.0, 10.0, false, false);
        assert_eq!(tool.tool_state("mode"), &serde_json::json!("idle"));
    }

    // ── Interior Selection tool behavioral tests ──────────────────
    //
    // The native tool had no unit tests; these check the basic shape
    // of interior selection — recursing into groups on click, and
    // partial-style selection on marquee.

    fn interior_selection_yaml_tool() -> Option<YamlTool> {
        use std::fs;
        use std::path::PathBuf;
        let ws_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !ws_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&ws_path).ok()?;
        let ws: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let spec_json = ws.get("tools")?.get("interior_selection")?;
        YamlTool::from_workspace_tool(spec_json)
    }

    fn model_with_rect_inside_group() -> Model {
        use crate::document::document::Document;
        use crate::geometry::element::{GroupElem, LayerElem};
        let rect = Element::Rect(RectElem {
            x: 50.0, y: 50.0, width: 20.0, height: 20.0,
            rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)),
            stroke: None,
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
        });
        let group = Element::Group(GroupElem {
            children: vec![std::rc::Rc::new(rect)],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps::default(),
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(group)],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        Model::new(
            Document {
                layers: vec![layer],
                selected_layer: 0,
                selection: Vec::new(),
                ..Document::default()
            },
            None,
        )
    }

    #[test]
    fn interior_selection_parity_click_enters_group() {
        let Some(mut tool) = interior_selection_yaml_tool() else { return };
        let mut model = model_with_rect_inside_group();
        // Click inside the rect (which lives at layer[0]/group[0]/rect[0]).
        tool.on_press(&mut model, 55.0, 55.0, false, false);
        tool.on_release(&mut model, 55.0, 55.0, false, false);
        let sel = &model.document().selection;
        assert_eq!(sel.len(), 1);
        assert_eq!(
            sel[0].path,
            vec![0, 0, 0],
            "interior selection should pick the leaf inside the group",
        );
    }

    #[test]
    fn interior_selection_parity_marquee_selects_partial() {
        let Some(mut tool) = interior_selection_yaml_tool() else { return };
        let mut model = model_with_rect_inside_group();
        tool.on_press(&mut model, 40.0, 40.0, false, false);
        tool.on_move(&mut model, 80.0, 80.0, false, false, true);
        tool.on_release(&mut model, 80.0, 80.0, false, false);
        // partial_select_in_rect produced a selection; entries are
        // SelectionKind::Partial so even whole-box coverage lists the
        // element with partial control points.
        assert!(!model.document().selection.is_empty());
    }

    // ── Polygon tool behavioral tests ──────────────────────────────

    fn polygon_yaml_tool() -> Option<YamlTool> {
        use std::fs;
        use std::path::PathBuf;
        let ws_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !ws_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&ws_path).ok()?;
        let ws: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let spec_json = ws.get("tools")?.get("polygon")?;
        YamlTool::from_workspace_tool(spec_json)
    }

    #[test]
    fn polygon_parity_draw_polygon() {
        let Some(mut tool) = polygon_yaml_tool() else { return };
        let mut model = empty_layer_model();
        tool.on_press(&mut model, 50.0, 50.0, false, false);
        tool.on_move(&mut model, 100.0, 50.0, false, false, true);
        tool.on_release(&mut model, 100.0, 50.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        if let Element::Polygon(p) = &*children[0] {
            assert_eq!(p.points.len(), 5);
        } else {
            panic!("expected Polygon element");
        }
    }

    #[test]
    fn polygon_parity_short_drag_no_polygon() {
        let Some(mut tool) = polygon_yaml_tool() else { return };
        let mut model = empty_layer_model();
        tool.on_press(&mut model, 50.0, 50.0, false, false);
        tool.on_release(&mut model, 50.0, 50.0, false, false);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            0,
        );
    }

    // ── Star tool behavioral tests ─────────────────────────────────

    fn star_yaml_tool() -> Option<YamlTool> {
        use std::fs;
        use std::path::PathBuf;
        let ws_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !ws_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&ws_path).ok()?;
        let ws: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let spec_json = ws.get("tools")?.get("star")?;
        YamlTool::from_workspace_tool(spec_json)
    }

    #[test]
    fn star_parity_draw_star() {
        let Some(mut tool) = star_yaml_tool() else { return };
        let mut model = empty_layer_model();
        tool.on_press(&mut model, 10.0, 20.0, false, false);
        tool.on_move(&mut model, 110.0, 120.0, false, false, true);
        tool.on_release(&mut model, 110.0, 120.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        if let Element::Polygon(p) = &*children[0] {
            // 5 outer points × 2 (alternating inner/outer) = 10 vertices.
            assert_eq!(p.points.len(), 10);
        } else {
            panic!("expected Polygon element");
        }
    }

    #[test]
    fn star_parity_zero_size_not_created() {
        let Some(mut tool) = star_yaml_tool() else { return };
        let mut model = empty_layer_model();
        tool.on_press(&mut model, 10.0, 20.0, false, false);
        tool.on_release(&mut model, 10.0, 20.0, false, false);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            0,
        );
    }

    #[test]
    fn star_parity_negative_drag_normalizes() {
        let Some(mut tool) = star_yaml_tool() else { return };
        let mut model = empty_layer_model();
        tool.on_press(&mut model, 100.0, 100.0, false, false);
        tool.on_move(&mut model, 0.0, 0.0, false, false, true);
        tool.on_release(&mut model, 0.0, 0.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        if let Element::Polygon(p) = &*children[0] {
            assert_eq!(p.points.len(), 10);
            // First outer point at top-center of the (normalized)
            // bounding box — center.x = 50, top.y = 0.
            assert!((p.points[0].0 - 50.0).abs() < 1e-9);
            assert!((p.points[0].1 - 0.0).abs() < 1e-9);
        } else {
            panic!("expected Polygon element");
        }
    }

    // ── Line tool behavioral tests ─────────────────────────────────

    fn line_yaml_tool() -> Option<YamlTool> {
        use std::fs;
        use std::path::PathBuf;
        let ws_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !ws_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&ws_path).ok()?;
        let ws: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let spec_json = ws.get("tools")?.get("line")?;
        YamlTool::from_workspace_tool(spec_json)
    }

    #[test]
    fn line_parity_draw_line() {
        let Some(mut tool) = line_yaml_tool() else { return };
        let mut model = empty_layer_model();
        tool.on_press(&mut model, 10.0, 20.0, false, false);
        tool.on_move(&mut model, 30.0, 40.0, false, false, true);
        tool.on_release(&mut model, 50.0, 60.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        if let Element::Line(line) = &*children[0] {
            assert_eq!(line.x1, 10.0);
            assert_eq!(line.y1, 20.0);
            assert_eq!(line.x2, 50.0);
            assert_eq!(line.y2, 60.0);
        } else {
            panic!("expected Line element");
        }
    }

    #[test]
    fn line_parity_short_line_not_created() {
        let Some(mut tool) = line_yaml_tool() else { return };
        let mut model = empty_layer_model();
        // Press and release at same point — hypot distance = 0.
        tool.on_press(&mut model, 10.0, 20.0, false, false);
        tool.on_release(&mut model, 10.0, 20.0, false, false);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            0,
        );
    }

    #[test]
    fn line_parity_idle_after_release() {
        let Some(mut tool) = line_yaml_tool() else { return };
        let mut model = empty_layer_model();
        assert_eq!(tool.tool_state("mode"), &serde_json::json!("idle"));
        tool.on_press(&mut model, 10.0, 20.0, false, false);
        assert_eq!(tool.tool_state("mode"), &serde_json::json!("drawing"));
        tool.on_release(&mut model, 50.0, 60.0, false, false);
        assert_eq!(tool.tool_state("mode"), &serde_json::json!("idle"));
    }

    #[test]
    fn line_parity_move_without_press_is_noop() {
        let Some(mut tool) = line_yaml_tool() else { return };
        let mut model = empty_layer_model();
        // on_mousemove's handler is guarded by `mode == "drawing"`;
        // without a prior on_mousedown, mode stays "idle" and nothing
        // happens.
        tool.on_move(&mut model, 50.0, 60.0, false, false, true);
        assert_eq!(tool.tool_state("mode"), &serde_json::json!("idle"));
    }

    // ── RoundedRect tool behavioral tests ──────────────────────────

    fn rounded_rect_yaml_tool() -> Option<YamlTool> {
        use std::fs;
        use std::path::PathBuf;
        let ws_path: PathBuf = [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "workspace",
            "workspace.json",
        ]
        .iter()
        .collect();
        if !ws_path.exists() {
            return None;
        }
        let raw = fs::read_to_string(&ws_path).ok()?;
        let ws: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let spec_json = ws.get("tools")?.get("rounded_rect")?;
        YamlTool::from_workspace_tool(spec_json)
    }

    #[test]
    fn rounded_rect_parity_draw_with_radius() {
        let Some(mut tool) = rounded_rect_yaml_tool() else { return };
        let mut model = empty_layer_model();
        tool.on_press(&mut model, 10.0, 20.0, false, false);
        tool.on_move(&mut model, 110.0, 70.0, false, false, true);
        tool.on_release(&mut model, 110.0, 70.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        if let Element::Rect(r) = &*children[0] {
            assert_eq!(r.x, 10.0);
            assert_eq!(r.y, 20.0);
            assert_eq!(r.width, 100.0);
            assert_eq!(r.height, 50.0);
            assert_eq!(r.rx, 10.0);
            assert_eq!(r.ry, 10.0);
        } else {
            panic!("expected Rect");
        }
    }

    #[test]
    fn rounded_rect_parity_zero_size_not_created() {
        let Some(mut tool) = rounded_rect_yaml_tool() else { return };
        let mut model = empty_layer_model();
        tool.on_press(&mut model, 10.0, 20.0, false, false);
        tool.on_release(&mut model, 10.0, 20.0, false, false);
        assert_eq!(
            model.document().layers[0].children().unwrap().len(),
            0,
        );
    }

    #[test]
    fn rounded_rect_parity_negative_drag_normalizes() {
        let Some(mut tool) = rounded_rect_yaml_tool() else { return };
        let mut model = empty_layer_model();
        tool.on_press(&mut model, 100.0, 80.0, false, false);
        tool.on_move(&mut model, 10.0, 20.0, false, false, true);
        tool.on_release(&mut model, 10.0, 20.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        if let Element::Rect(r) = &*children[0] {
            assert_eq!(r.x, 10.0);
            assert_eq!(r.y, 20.0);
            assert_eq!(r.width, 90.0);
            assert_eq!(r.height, 60.0);
            assert_eq!(r.rx, 10.0);
        } else {
            panic!("expected Rect");
        }
    }

    #[test]
    fn rect_parity_uses_model_defaults() {
        use crate::geometry::element::{Color, Fill, Stroke};
        let Some(mut tool) = rect_yaml_tool() else { return };
        let mut model = empty_layer_model();
        model.default_fill = Some(Fill::new(Color::rgb(1.0, 0.0, 0.0)));
        model.default_stroke = Some(Stroke::new(Color::rgb(0.0, 0.0, 1.0), 3.0));
        tool.on_press(&mut model, 10.0, 20.0, false, false);
        tool.on_move(&mut model, 110.0, 70.0, false, false, true);
        tool.on_release(&mut model, 110.0, 70.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        if let Element::Rect(r) = &*children[0] {
            assert_eq!(r.fill, Some(Fill::new(Color::rgb(1.0, 0.0, 0.0))));
            assert_eq!(r.stroke, Some(Stroke::new(Color::rgb(0.0, 0.0, 1.0), 3.0)));
        } else {
            panic!("expected Rect");
        }
    }

    #[test]
    fn selection_parity_click_inside_group_selects_group() {
        // Layer 0 → Group 0 → Rect (0, 0, 10, 10). Click at (5, 5)
        // (inside the rect, inside the group). Selection-tool hit_test
        // is the flat variant — stops at direct layer children — so the
        // hit path should be the group's [0, 0]. set_selection must
        // then make the group the selection.
        let Some(mut tool) = selection_yaml_tool() else { return };
        let mut model = {
            use crate::document::document::Document;
            use crate::geometry::element::{
                LayerElem, GroupElem, RectElem, Color, Fill,
            };
            let rect = Element::Rect(RectElem {
                x: 0.0, y: 0.0, width: 10.0, height: 10.0,
                rx: 0.0, ry: 0.0,
                fill: Some(Fill::new(Color::BLACK)), stroke: None,
                common: CommonProps::default(),
                fill_gradient: None, stroke_gradient: None,
            });
            let group = Element::Group(GroupElem {
                children: vec![std::rc::Rc::new(rect)],
                isolated_blending: false, knockout_group: false,
                common: CommonProps::default(),
            });
            let layer = Element::Layer(LayerElem {
                children: vec![std::rc::Rc::new(group)],
                isolated_blending: false, knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
            });
            Model::new(
                Document {
                    layers: vec![layer],
                    selected_layer: 0, selection: Vec::new(),
                    ..Document::default()
                },
                None,
            )
        };
        tool.on_press(&mut model, 5.0, 5.0, false, false);
        tool.on_release(&mut model, 5.0, 5.0, false, false);
        let sel = &model.document().selection;
        // ONLY THE NAMED PATH (§20, implemented 2026-07-29). This assertion
        // used to require TWO entries -- the group AND its child -- "per the
        // layers-panel selection-square convention", because `doc.set_selection`
        // expanded containers so the panel would mark descendant rows. That put
        // a fact about how a panel DRAWS into the document's selection, and it
        // is the root of eight defects: `copy_selection` read the group and its
        // member as PEERS and copied each, damaging the source.
        assert_eq!(
            sel.len(), 1,
            "click inside a group selects the GROUP ALONE; got {:?}",
            sel.iter().map(|s| &s.path).collect::<Vec<_>>(),
        );
        assert_eq!(sel[0].path, vec![0, 0], "and that path is the group's");

        // THE 'AS IF' SURVIVES, which is the half that matters to the artist
        // (JYH, council 2026-07-29: "it should be as if the children are
        // selected too"). The child's row is still marked -- the shorthand is
        // expanded at the point of USE, not written into the model.
        let paths: std::collections::HashSet<_> = sel.iter().map(|s| s.path.clone()).collect();
        use crate::document::controller::path_is_selected_or_under;
        assert!(path_is_selected_or_under(&paths, &vec![0, 0]),
                "the group's own row is marked");
        assert!(path_is_selected_or_under(&paths, &vec![0, 0, 0]),
                "and so is its child's -- the panel shows the whole subtree");
    }

    #[test]
    fn selection_parity_undo_after_click_drag_keeps_new_selection() {
        // Bug repro from manual SEL-170 follow-up: select element A,
        // then click+drag element B, then undo. Expected: B at original
        // position AND B selected (the click selected B before the
        // drag, and undo should only revert the drag's mutation, not
        // the selection change). Bug was: undo restored A as the
        // selection because doc.snapshot was taken on mousedown
        // BEFORE the click set the new selection.
        let Some(mut tool) = selection_yaml_tool() else { return };
        // Two-rect fixture: rect A at (0, 0, 10, 10) and rect B at
        // (50, 50, 20, 20). Both children of the same layer.
        let mut model = {
            use crate::document::document::Document;
            use crate::geometry::element::{LayerElem, RectElem, Color, Fill};
            let a = Element::Rect(RectElem {
                x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
                fill: Some(Fill::new(Color::BLACK)),
                stroke: None, common: CommonProps::default(),
                fill_gradient: None, stroke_gradient: None,
            });
            let b = Element::Rect(RectElem {
                x: 50.0, y: 50.0, width: 20.0, height: 20.0, rx: 0.0, ry: 0.0,
                fill: Some(Fill::new(Color::BLACK)),
                stroke: None, common: CommonProps::default(),
                fill_gradient: None, stroke_gradient: None,
            });
            let layer = Element::Layer(LayerElem {
                children: vec![std::rc::Rc::new(a), std::rc::Rc::new(b)],
                isolated_blending: false, knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
            });
            Model::new(
                Document {
                    layers: vec![layer],
                    selected_layer: 0,
                    selection: Vec::new(),
                    ..Document::default()
                },
                None,
            )
        };
        // Pre-select A.
        Controller::select_element(&mut model, &vec![0, 0]);
        assert_eq!(model.document().selection[0].path, vec![0, 0],
            "precondition: A selected");
        // Click on B and drag 10 px right, then release.
        tool.on_press(&mut model, 60.0, 60.0, false, false);
        tool.on_move(&mut model, 70.0, 60.0, false, false, true);
        tool.on_release(&mut model, 70.0, 60.0, false, false);
        // After drag: B selected, B at (60, 50).
        assert_eq!(model.document().selection[0].path, vec![0, 1],
            "after click+drag: B selected");
        if let Element::Rect(r) =
            &**model.document().layers[0].children().unwrap().get(1).unwrap()
        {
            assert_eq!(r.x, 60.0, "B moved by drag delta");
        } else { panic!("expected Rect at index 1"); }
        // Undo.
        model.undo();
        // B at original position.
        if let Element::Rect(r) =
            &**model.document().layers[0].children().unwrap().get(1).unwrap()
        {
            assert_eq!(r.x, 50.0, "after undo: B back at original x");
        } else { panic!("expected Rect at index 1"); }
        // B still selected — NOT A. This is the bug fix assertion.
        assert_eq!(
            model.document().selection.len(), 1,
            "after undo: still single-element selection",
        );
        assert_eq!(
            model.document().selection[0].path,
            vec![0, 1],
            "after undo: B is selected (not A); the click's selection \
             change is not coupled to the drag's undo step",
        );
    }

    #[test]
    fn selection_parity_mid_drag_alt_preview_shows_real_copy() {
        // Selection-tool counterpart: during alt-preview, doc must
        // contain original (snapped to press) + real copy at cursor.
        let Some(mut tool) = selection_yaml_tool() else { return };
        let mut model = selection_parity_model();
        Controller::select_element(&mut model, &vec![0, 0]);
        let n_before =
            model.document().layers[0].children().unwrap().len();
        tool.on_press(&mut model, 60.0, 60.0, false, false);
        tool.on_move(&mut model, 65.0, 65.0, false, false, true);
        // Alt pressed mid-drag — enter preview.
        tool.on_move(&mut model, 80.0, 70.0, false, true, true);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(
            children.len(),
            n_before + 1,
            "during preview the document holds original + real copy",
        );
        // Original was at (50, 50); preview restores it to (50, 50).
        if let Element::Rect(r) = &*children[0] {
            assert_eq!(r.x, 50.0, "original snapped back to press");
            assert_eq!(r.y, 50.0, "original y restored");
        } else {
            panic!("expected Rect at index 0 (original)");
        }
        // Copy at press(60,60) + (cursor - press)(20,10) = (70,60) but
        // the rect's x/y is (50,50) + (cursor - press)(20,10)=(70,60).
        // Press was at (60,60), cursor is (80,70), delta=(20,10).
        // Original sits at (50,50); copy sits at (50+20, 50+10) = (70, 60).
        if let Element::Rect(r) = &*children[1] {
            assert_eq!(r.x, 70.0, "copy x at original + (cursor - press)");
            assert_eq!(r.y, 60.0, "copy y at original + (cursor - press)");
        } else {
            panic!("expected Rect at index 1 (live copy)");
        }
    }

    #[test]
    fn selection_parity_mid_drag_alt_released_before_mouseup_no_copy() {
        // Selection-tool counterpart of the partial_selection test.
        // Press WITHOUT Alt, drag, press Alt mid-drag, release Alt
        // before mouseup. Should land original at the cursor with
        // exactly one element (no copy).
        let Some(mut tool) = selection_yaml_tool() else { return };
        let mut model = selection_parity_model();
        Controller::select_element(&mut model, &vec![0, 0]);
        let n_before =
            model.document().layers[0].children().unwrap().len();
        tool.on_press(&mut model, 60.0, 60.0, false, false);
        tool.on_move(&mut model, 65.0, 65.0, false, false, true);
        tool.on_move(&mut model, 80.0, 65.0, false, true, true);
        tool.on_move(&mut model, 100.0, 65.0, false, false, true);
        tool.on_release(&mut model, 100.0, 65.0, false, false);
        let children = model.document().layers[0].children().unwrap();
        assert_eq!(
            children.len(),
            n_before,
            "alt-released-before-mouseup is a normal move; no copy",
        );
        // Original was at (50, 50); press at (60, 60); release at
        // (100, 65) → cursor delta from press = (40, 5) → original
        // at (90, 55).
        if let Element::Rect(r) = &*children[0] {
            assert_eq!(r.x, 90.0, "original at press + (cursor - press) x");
            assert_eq!(r.y, 55.0, "original at press + (cursor - press) y");
        } else {
            panic!("expected Rect at index 0");
        }
    }

    #[test]
    fn selection_parity_alt_captured_at_press_not_move() {
        // If Alt is released between press and first move, the copy
        // still happens — the native tool captures alt_held on press
        // and uses it through the drag, ignoring per-move alt state.
        let Some(mut tool) = selection_yaml_tool() else { return };
        let mut model = selection_parity_model();
        Controller::select_element(&mut model, &vec![0, 0]);
        let children_before =
            model.document().layers[0].children().unwrap().len();
        // Press with alt held, but first move reports alt=false.
        tool.on_press(&mut model, 60.0, 60.0, false, true);
        tool.on_move(&mut model, 65.0, 65.0, false, false, true);
        tool.on_release(&mut model, 65.0, 65.0, false, false);
        // A copy should still have been made — alt_held was captured
        // at press time.
        let children_after =
            model.document().layers[0].children().unwrap().len();
        assert_eq!(
            children_after,
            children_before + 1,
            "drop of Alt mid-drag should not cancel the copy — alt_held \
             is captured at press time",
        );
    }

    // ── Scale tool — CR-012 regression ─────────────────────────────
    //
    // Mirror of JasSwift scaleCustomRefPivotsAboutDocPointAtNonIdentityView.
    // Guards CR-012: at a non-identity view, a plain-click reference
    // point must be UNPROJECTED from screen to DOCUMENT space before it
    // is stored, so a later Scale drag pivots about the document point
    // under the cursor, not about the raw screen pixel. The fix lives in
    // scale.yaml's on_mouseup (set transform_reference_point from
    // event.doc_x/doc_y) plus the payload builder that converts screen ->
    // doc using the model view transform; this test would FAIL pre-fix
    // (pivot at doc (10,20) gives apply_point(0,0) ~= (-10,-20)).

    /// Load the real Scale tool from the embedded workspace bundle.
    fn scale_yaml_tool() -> Option<YamlTool> {
        use crate::interpreter::workspace::Workspace;
        let ws = Workspace::load()?;
        let scale_spec = ws.data().get("tools")?.get("scale")?;
        YamlTool::from_workspace_tool(scale_spec)
    }

    /// One-layer document with a single stroked 100x100 rect at doc
    /// (0,0), selected via element path [0,0] — the CR-012 fixture.
    fn scale_cr012_model() -> Model {
        use crate::document::document::ElementSelection;
        use crate::geometry::element::Stroke;
        let rect = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 100.0, height: 100.0,
            rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)),
            stroke: Some(Stroke::new(Color::BLACK, 1.0)),
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(rect)],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        Model::new(
            Document {
                layers: vec![layer],
                selected_layer: 0,
                selection: vec![ElementSelection::all(vec![0, 0])],
                ..Document::default()
            },
            None,
        )
    }

    #[test]
    fn scale_custom_ref_pivots_about_doc_point_at_non_identity_view() {
        let Some(mut tool) = scale_yaml_tool() else { return };
        let mut model = scale_cr012_model();
        // Non-identity view: screen = doc*2 + (10,20)
        //   => doc = (screen - offset) / zoom.
        model.zoom_level    = 2.0;
        model.view_offset_x = 10.0;
        model.view_offset_y = 20.0;

        // Gesture 1 — plain click at SCREEN (10,20) -> doc (0,0):
        // set the custom reference point. No move => no scale, just the
        // transform_reference_point write.
        tool.on_press(&mut model, 10.0, 20.0, false, false);
        tool.on_release(&mut model, 10.0, 20.0, false, false);

        // Gesture 2 — scale drag:
        //   press  SCREEN (210,220) -> doc (100,100)
        //   move   SCREEN (410,420) -> doc (200,200)  [dragging set]
        //   release SCREEN (410,420)
        // With pivot (0,0): sx = sy = (200-0)/(100-0) = 2.
        tool.on_press(&mut model, 210.0, 220.0, false, false);
        tool.on_move(&mut model, 410.0, 420.0, false, false, true);
        tool.on_release(&mut model, 410.0, 420.0, false, false);

        // The committed scale lives in a Transformed WRAPPER around the rect
        // (route 4 slice 5); the frame it gives the rect is the scale, and the
        // rect's local x/y/w/h stay unchanged.
        let elem = model
            .document()
            .get_element(&vec![0, 0])
            .expect("selected rect must exist after the gesture");
        assert!(matches!(elem, crate::geometry::element::Element::Live(
            crate::geometry::live::LiveVariant::Transformed(_))), "a wrapper: {elem:?}");
        let t = elem.child_frame_transform().unwrap_or_default();

        let tol = 1e-6;
        // The reference (doc (0,0)) is the FIXED point of the scale.
        let (fx, fy) = t.apply_point(0.0, 0.0);
        assert!(
            (fx - 0.0).abs() < tol && (fy - 0.0).abs() < tol,
            "reference point must be the fixed point: apply_point(0,0) = \
             ({fx}, {fy}), expected (0, 0). A pre-fix screen-space pivot \
             would land near (-10, -20).",
        );
        // The opposite corner doubles about (0,0).
        let (ox, oy) = t.apply_point(100.0, 100.0);
        assert!(
            (ox - 200.0).abs() < tol && (oy - 200.0).abs() < tol,
            "opposite corner must double: apply_point(100,100) = \
             ({ox}, {oy}), expected (200, 200).",
        );
    }

    // ── Rotate / Shear tools — gesture-seam parity ─────────────────
    //
    // The REFERENCE seam tests for the Rotate and Shear transform
    // tools (the other three apps port from these). They exercise the
    // shared transform-tool gesture contract through the live YamlTool
    // event seam (on_press / on_move / on_release / on_key_event),
    // never poking handlers directly:
    //
    //   1. click-only (press+release, no move) WRITES the pivot
    //      (state.transform_reference_point) and mutates NOTHING in the
    //      document — moved stays false so the apply branch never runs.
    //   2. a real drag (move past the >2px threshold) APPLIES the
    //      transform. Proven by the post-transform SELECTION BBOX dims:
    //      a 100x40 rect rotated 90deg about its centre swaps to ~40x100;
    //      sheared 45deg horizontally widens to ~140x40 (and the bbox
    //      shifts left). can_undo is true after the journaled commit.
    //   3. a SUB-THRESHOLD drag (<2px) leaves moved=false -> the apply
    //      branch never runs -> document UNCHANGED, can_undo false.
    //   4. Escape MID-DRAG (mode back to idle) makes the following
    //      mouseup's `mode == 'rotating'/'shearing'` guard fail, so the
    //      transform that case 2 proves WOULD fire is suppressed ->
    //      document UNCHANGED. Non-vacuous precisely because case 2
    //      shows the identical press+move+release path DOES mutate.
    //
    // The load-bearing geometry check is the transformed bbox (computed
    // by `selection_transformed_bbox`, which DOES apply common.transform
    // — Element::bounds() reports only LOCAL geometry and would be blind
    // to the baked matrix). Mutation-proven: flipping an expected bbox
    // dim makes the apply case fail (see the commit message / report).

    /// Load the real Rotate tool from the embedded workspace bundle.
    fn rotate_yaml_tool() -> Option<YamlTool> {
        use crate::interpreter::workspace::Workspace;
        let ws = Workspace::load()?;
        let spec = ws.data().get("tools")?.get("rotate")?;
        YamlTool::from_workspace_tool(spec)
    }

    /// Load the real Shear tool from the embedded workspace bundle.
    fn shear_yaml_tool() -> Option<YamlTool> {
        use crate::interpreter::workspace::Workspace;
        let ws = Workspace::load()?;
        let spec = ws.data().get("tools")?.get("shear")?;
        YamlTool::from_workspace_tool(spec)
    }

    /// One-layer document with a single stroked NON-SQUARE 100x40 rect
    /// at doc (0,0), selected via element path [0,0]. The aspect ratio
    /// is the whole point: a 90deg rotation about the centre SWAPS the
    /// bbox dims (100x40 -> 40x100), a swap a square could never show.
    fn transform_nonsquare_model() -> Model {
        use crate::document::document::ElementSelection;
        use crate::geometry::element::Stroke;
        let rect = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 100.0, height: 40.0,
            rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)),
            stroke: Some(Stroke::new(Color::BLACK, 1.0)),
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(rect)],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        Model::new(
            Document {
                layers: vec![layer],
                selected_layer: 0,
                selection: vec![ElementSelection::all(vec![0, 0])],
                ..Document::default()
            },
            None,
        )
    }

    /// Axis-aligned bounding box of the element at `path`, in DOCUMENT
    /// space, WITH its `common.transform` applied. Returns
    /// `(min_x, min_y, width, height)`.
    ///
    /// This is the load-bearing helper: the transform tools bake their
    /// matrix into `common.transform` (via `compose_matrix_over_paths`),
    /// leaving the rect's LOCAL x/y/w/h untouched — so the element's
    /// local bounds alone are blind to a rotate/shear. We therefore take
    /// the element's LOCAL geometric bounds, map its four corners through
    /// the transform, and re-derive the axis-aligned box. With identity
    /// transform this is a no-op, so it also validates the click-only /
    /// sub-threshold / escape cases honestly (their bbox stays 100x40).
    ///
    /// `geometric_bounds` (not `bounds`) so the 1px stroke inflation does
    /// not bleed into the dims — the fixture's stroke is there only to
    /// match the scale fixture, not to be measured.
    fn selection_transformed_bbox(
        model: &Model, path: &[usize],
    ) -> (f64, f64, f64, f64) {
        let elem = model
            .document()
            .get_element(&path.to_vec())
            .expect("selected element must exist");
        let (lx, ly, lw, lh) = elem.geometric_bounds(); // LOCAL geometry, no stroke
        let t = elem.transform().copied().unwrap_or_default();
        let corners = [
            (lx, ly), (lx + lw, ly), (lx + lw, ly + lh), (lx, ly + lh),
        ];
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for (cx, cy) in corners {
            let (tx, ty) = t.apply_point(cx, cy);
            min_x = min_x.min(tx);
            min_y = min_y.min(ty);
            max_x = max_x.max(tx);
            max_y = max_y.max(ty);
        }
        (min_x, min_y, max_x - min_x, max_y - min_y)
    }

    /// Canonical document JSON for the "unchanged?" comparison — the
    /// same canonicalization the cross-language byte-gate uses.
    fn doc_json(model: &Model) -> String {
        crate::geometry::test_json::document_to_test_json(model.document())
    }

    /// Read `state.transform_reference_point` back out of the tool's
    /// own store as `(rx, ry)`, or `None` if unset / malformed. The
    /// stored list elements may be int- or float-typed JSON (see
    /// `value_to_json`'s whole-number folding), so we coerce via `as_f64`.
    fn read_ref_point(tool: &YamlTool) -> Option<(f64, f64)> {
        let ctx = tool.store.eval_context();
        let arr = ctx.get("state")?.get("transform_reference_point")?.as_array()?;
        if arr.len() < 2 {
            return None;
        }
        Some((arr[0].as_f64()?, arr[1].as_f64()?))
    }

    // ── Rotate ─────────────────────────────────────────────────────

    #[test]
    fn rotate_parity_click_only_sets_ref_and_does_not_transform() {
        let Some(mut tool) = rotate_yaml_tool() else { return };
        let mut model = transform_nonsquare_model();
        let before = doc_json(&model);

        // Plain click at doc (10, 20): press+release at the SAME point,
        // no move => moved stays false => the apply branch never runs,
        // the else branch writes transform_reference_point.
        tool.on_press(&mut model, 10.0, 20.0, false, false);
        tool.on_release(&mut model, 10.0, 20.0, false, false);

        // Pivot was stored in the tool's global state (handler-written,
        // not bridged), readable as state.transform_reference_point.
        // Compare numerically (the list may carry int- or float-typed
        // JSON depending on value_to_json's whole-number folding).
        let rp = read_ref_point(&tool);
        assert!(
            rp.is_some_and(|(rx, ry)| (rx - 10.0).abs() < 1e-9 && (ry - 20.0).abs() < 1e-9),
            "click-only must store the pivot at the click's doc point, got {rp:?}",
        );

        // Document is byte-identical and nothing is undoable.
        assert_eq!(doc_json(&model), before, "click-only must not mutate the document");
        assert!(!model.can_undo(), "click-only must leave no undo step");
        let (_, _, w, h) = selection_transformed_bbox(&model, &[0, 0]);
        assert!(
            (w - 100.0).abs() < 0.5 && (h - 40.0).abs() < 0.5,
            "bbox must stay 100x40 after a click-only gesture, got {w}x{h}",
        );
    }

    #[test]
    fn rotate_parity_drag_applies_90deg_and_swaps_bbox() {
        let Some(mut tool) = rotate_yaml_tool() else { return };
        let mut model = transform_nonsquare_model();

        // Seed the pivot at the selection CENTRE (50, 20) via a
        // click-only gesture (the production path that writes it).
        tool.on_press(&mut model, 50.0, 20.0, false, false);
        tool.on_release(&mut model, 50.0, 20.0, false, false);
        assert!(!model.can_undo(), "seeding the pivot must not create an undo step");

        // Rotate drag for theta = +90deg about (50, 20):
        //   press  doc (150, 20)  -> atan2(0, 100)   = 0deg
        //   cursor doc (50, 120)  -> atan2(100, 0)   = 90deg
        //   theta = 90 - 0 = 90deg. Move is >2px => moved = true.
        tool.on_press(&mut model, 150.0, 20.0, false, false);
        tool.on_move(&mut model, 50.0, 120.0, false, false, true);
        tool.on_release(&mut model, 50.0, 120.0, false, false);

        // A 90deg rotation about the centre SWAPS the bbox dims.
        let (_, _, w, h) = selection_transformed_bbox(&model, &[0, 0]);
        assert!(
            (w - 40.0).abs() < 0.5 && (h - 100.0).abs() < 0.5,
            "90deg rotation must swap bbox dims to ~40x100, got {w}x{h}",
        );
        assert!(model.can_undo(), "the journaled rotate commit must be undoable");
    }

    #[test]
    fn rotate_parity_subthreshold_drag_does_not_transform() {
        let Some(mut tool) = rotate_yaml_tool() else { return };
        let mut model = transform_nonsquare_model();
        // Pre-seed a pivot so the only variable is the drag distance.
        tool.on_press(&mut model, 50.0, 20.0, false, false);
        tool.on_release(&mut model, 50.0, 20.0, false, false);
        let before = doc_json(&model);

        // Press, then a 1px move (<2px on both axes => moved stays
        // false), then release. The apply branch must not run.
        tool.on_press(&mut model, 150.0, 20.0, false, false);
        tool.on_move(&mut model, 151.0, 21.0, false, false, true);
        tool.on_release(&mut model, 151.0, 21.0, false, false);

        assert_eq!(doc_json(&model), before, "a sub-threshold drag must not mutate");
        assert!(!model.can_undo(), "a sub-threshold drag must leave no undo step");
        let (_, _, w, h) = selection_transformed_bbox(&model, &[0, 0]);
        assert!(
            (w - 100.0).abs() < 0.5 && (h - 40.0).abs() < 0.5,
            "bbox must stay 100x40 after a sub-threshold drag, got {w}x{h}",
        );
    }

    #[test]
    fn rotate_parity_escape_mid_drag_suppresses_apply() {
        let Some(mut tool) = rotate_yaml_tool() else { return };
        let mut model = transform_nonsquare_model();
        tool.on_press(&mut model, 50.0, 20.0, false, false);
        tool.on_release(&mut model, 50.0, 20.0, false, false);
        let before = doc_json(&model);

        // Begin the SAME 90deg drag proven to mutate in the apply
        // case, but press Escape BEFORE releasing. Escape sets mode
        // back to idle, so the subsequent mouseup's
        // `mode == 'rotating'` guard fails and the apply is suppressed.
        tool.on_press(&mut model, 150.0, 20.0, false, false);
        tool.on_move(&mut model, 50.0, 120.0, false, false, true);
        tool.on_key_event(&mut model, "Escape", KeyMods::default());
        tool.on_release(&mut model, 50.0, 120.0, false, false);

        assert_eq!(
            doc_json(&model), before,
            "Escape mid-drag must suppress the apply that case 2 proves would fire",
        );
        assert!(!model.can_undo(), "an escaped rotate must leave no undo step");
        let (_, _, w, h) = selection_transformed_bbox(&model, &[0, 0]);
        assert!(
            (w - 100.0).abs() < 0.5 && (h - 40.0).abs() < 0.5,
            "bbox must stay 100x40 after an escaped rotate, got {w}x{h}",
        );
    }

    // ── Shear ──────────────────────────────────────────────────────

    #[test]
    fn shear_parity_click_only_sets_ref_and_does_not_transform() {
        let Some(mut tool) = shear_yaml_tool() else { return };
        let mut model = transform_nonsquare_model();
        let before = doc_json(&model);

        tool.on_press(&mut model, 10.0, 20.0, false, false);
        tool.on_release(&mut model, 10.0, 20.0, false, false);

        let rp = read_ref_point(&tool);
        assert!(
            rp.is_some_and(|(rx, ry)| (rx - 10.0).abs() < 1e-9 && (ry - 20.0).abs() < 1e-9),
            "click-only must store the pivot at the click's doc point, got {rp:?}",
        );

        assert_eq!(doc_json(&model), before, "click-only must not mutate the document");
        assert!(!model.can_undo(), "click-only must leave no undo step");
        let (_, _, w, h) = selection_transformed_bbox(&model, &[0, 0]);
        assert!(
            (w - 100.0).abs() < 0.5 && (h - 40.0).abs() < 0.5,
            "bbox must stay 100x40 after a click-only gesture, got {w}x{h}",
        );
    }

    #[test]
    fn shear_parity_drag_applies_horizontal_shear_and_widens_bbox() {
        let Some(mut tool) = shear_yaml_tool() else { return };
        let mut model = transform_nonsquare_model();

        // Seed the pivot at the selection CENTRE (50, 20).
        tool.on_press(&mut model, 50.0, 20.0, false, false);
        tool.on_release(&mut model, 50.0, 20.0, false, false);
        assert!(!model.can_undo(), "seeding the pivot must not create an undo step");

        // Shift-constrained HORIZONTAL shear, k = 1 (angle = 45deg):
        //   press  doc (50, 60)  -> |press_y - ref_y| = 40
        //   cursor doc (90, 60)  -> dx = 40 (dominant-x), dy = 0
        //   k = dx / 40 = 1.0  =>  angle = atan(1) = 45deg.
        // Shift is the FIRST bool arg to the seam methods.
        tool.on_press(&mut model, 50.0, 60.0, true, false);
        tool.on_move(&mut model, 90.0, 60.0, true, false, true);
        tool.on_release(&mut model, 90.0, 60.0, true, false);

        // Horizontal shear widens the bbox (100 + k*height = 140),
        // keeps the height (40), and shifts the box LEFT (min_x = -20:
        // the top edge slides left, the bottom edge slides right).
        let (min_x, _, w, h) = selection_transformed_bbox(&model, &[0, 0]);
        assert!(
            (w - 140.0).abs() < 0.5,
            "horizontal shear must widen bbox to ~140, got width {w}",
        );
        assert!(
            (h - 40.0).abs() < 0.5,
            "horizontal shear must keep height ~40, got {h}",
        );
        assert!(
            (min_x - (-20.0)).abs() < 0.5,
            "horizontal shear about the centre must push min_x to ~-20, got {min_x}",
        );
        assert!(model.can_undo(), "the journaled shear commit must be undoable");
    }

    /// What lies level with the fixed point does not slide, so a press there
    /// leads nothing; one nearly level slides no more than by 89.9 degrees, as
    /// in the options dialog. It was a shape stretched billions of times.
    #[test]
    fn shear_parity_a_press_level_with_the_fixed_point_does_not_tear_the_shape() {
        // press, release, shift, and how wide the rect of 100 by 40 is then.
        let steep = 40.0 * 89.9_f64.to_radians().tan();
        for (press, to, shift, wide) in [
            ((90.0, 20.0), (130.0, 20.0), true, 100.0),
            ((90.0, 20.000_000_001_5), (130.0, 20.0), true, 100.0 + steep),
            ((90.0, 20.01), (130.0, 20.01), true, 100.0 + steep),
            ((50.0, 20.0), (50.0, 60.0), false, 100.0),
            ((90.0, 25.0), (130.0, 25.0), true, 100.0 + 40.0 * 8.0),
        ] {
            let Some(mut tool) = shear_yaml_tool() else { return };
            let mut model = transform_nonsquare_model();
            tool.on_press(&mut model, 50.0, 20.0, false, false);
            tool.on_release(&mut model, 50.0, 20.0, false, false);
            tool.on_press(&mut model, press.0, press.1, shift, false);
            tool.on_move(&mut model, to.0, to.1, shift, false, true);
            tool.on_release(&mut model, to.0, to.1, shift, false);
            let (_, _, w, h) = selection_transformed_bbox(&model, &[0, 0]);
            assert!((w - wide).abs() < 1e-3 * wide && (h - 40.0).abs() < 1e-6, "{press:?}: {w} by {h}, not {wide}");
            assert_eq!(model.can_undo(), wide > 100.0, "{press:?}");
        }
    }

    #[test]
    fn shear_parity_subthreshold_drag_does_not_transform() {
        let Some(mut tool) = shear_yaml_tool() else { return };
        let mut model = transform_nonsquare_model();
        tool.on_press(&mut model, 50.0, 20.0, false, false);
        tool.on_release(&mut model, 50.0, 20.0, false, false);
        let before = doc_json(&model);

        // 1px move on both axes (<2px => moved stays false).
        tool.on_press(&mut model, 50.0, 60.0, true, false);
        tool.on_move(&mut model, 51.0, 61.0, true, false, true);
        tool.on_release(&mut model, 51.0, 61.0, true, false);

        assert_eq!(doc_json(&model), before, "a sub-threshold drag must not mutate");
        assert!(!model.can_undo(), "a sub-threshold drag must leave no undo step");
        let (_, _, w, h) = selection_transformed_bbox(&model, &[0, 0]);
        assert!(
            (w - 100.0).abs() < 0.5 && (h - 40.0).abs() < 0.5,
            "bbox must stay 100x40 after a sub-threshold drag, got {w}x{h}",
        );
    }

    #[test]
    fn shear_parity_escape_mid_drag_suppresses_apply() {
        let Some(mut tool) = shear_yaml_tool() else { return };
        let mut model = transform_nonsquare_model();
        tool.on_press(&mut model, 50.0, 20.0, false, false);
        tool.on_release(&mut model, 50.0, 20.0, false, false);
        let before = doc_json(&model);

        // The SAME k=1 shear drag that case 2 proves mutates, but
        // Escape before release suppresses the apply.
        tool.on_press(&mut model, 50.0, 60.0, true, false);
        tool.on_move(&mut model, 90.0, 60.0, true, false, true);
        tool.on_key_event(&mut model, "Escape", KeyMods::default());
        tool.on_release(&mut model, 90.0, 60.0, true, false);

        assert_eq!(
            doc_json(&model), before,
            "Escape mid-drag must suppress the apply that case 2 proves would fire",
        );
        assert!(!model.can_undo(), "an escaped shear must leave no undo step");
        let (_, _, w, h) = selection_transformed_bbox(&model, &[0, 0]);
        assert!(
            (w - 100.0).abs() < 0.5 && (h - 40.0).abs() < 0.5,
            "bbox must stay 100x40 after an escaped shear, got {w}x{h}",
        );
    }

    // ── Zoom / Hand tools — VIEWPORT gesture-seam parity ───────────
    //
    // The REFERENCE seam tests for the Zoom and Hand VIEWPORT tools.
    // Unlike the transform tools (Scale/Rotate/Shear) these do NOT
    // mutate the document — they change VIEW STATE only:
    //   model.zoom_level, model.view_offset_x, model.view_offset_y.
    // So the load-bearing assertions are on those three fields, read
    // back directly off the model after driving the live YamlTool
    // event seam (on_press / on_move / on_release / on_key_event),
    // never poking handlers. The document must stay byte-identical and
    // can_undo must stay false: a view change is not a journaled edit.
    //
    // The tools read SCREEN coords (event.x / event.y), so the seam is
    // driven with screen pixels. At the default identity view (zoom 1,
    // offset 0) screen == doc, but every assertion is against the raw
    // view-state numbers, not doc coords.
    //
    // The exact numbers come straight from the production effects:
    //
    //   HAND  doc.pan.apply  (effects.rs):
    //       view_offset_x = initial_offx + (cursor_x - press_x)
    //       view_offset_y = initial_offy + (cursor_y - press_y)
    //     i.e. the offset shifts by EXACTLY the screen drag delta,
    //     SAME sign (drag right => offset increases). Idempotent:
    //     recomputed from press+initial each move, not accumulated.
    //
    //   ZOOM  click (no drag) => dispatch zoom_in / zoom_out =>
    //     doc.zoom.apply (effects.rs) with factor read from the
    //     embedded bundle's preferences.viewport.zoom_step == 1.2:
    //       z_new  = (z * factor).clamp(min,max)
    //       doc_a  = (anchor - off) / z            (anchor = event.x/y)
    //       off_new = anchor - doc_a * z_new
    //     zoom_in  factor = zoom_step       = 1.2
    //     zoom_out factor = 1.0 / zoom_step ~= 0.833333…
    //     Direction is keyed on Alt AT PRESS (alt_at_press), not at
    //     release. The anchor recenter keeps the clicked SCREEN point
    //     glued to its document point: at identity view a click at
    //     screen (sx,sy) gives off_new = sx - sx*z_new = sx*(1 - z_new).
    //
    // The zoom_step (1.2) is READ from the bundle at dispatch time
    // (YamlTool::dispatch loads preferences from Workspace::load()),
    // so these tests exercise the REAL production zoom factor — it is
    // asserted, never hardcoded as a guess.
    //
    // Mutation-proven: the apply cases assert the exact post-gesture
    // zoom_level / view_offset; flipping any expected number makes the
    // case fail (see the report). The Escape / no-op cases are
    // non-vacuous precisely because the matching apply case proves the
    // identical-but-uninterrupted path DOES move the view.

    /// Load the real Zoom tool from the embedded workspace bundle.
    fn zoom_yaml_tool() -> Option<YamlTool> {
        use crate::interpreter::workspace::Workspace;
        let ws = Workspace::load()?;
        let spec = ws.data().get("tools")?.get("zoom")?;
        YamlTool::from_workspace_tool(spec)
    }

    /// Load the real Hand tool from the embedded workspace bundle.
    fn hand_yaml_tool() -> Option<YamlTool> {
        use crate::interpreter::workspace::Workspace;
        let ws = Workspace::load()?;
        let spec = ws.data().get("tools")?.get("hand")?;
        YamlTool::from_workspace_tool(spec)
    }

    /// Read `preferences.viewport.zoom_step` out of the embedded bundle
    /// so the tests assert against the REAL production factor rather
    /// than a hardcoded guess. Panics loudly if the bundle is missing
    /// the key (the tests are meaningless without it).
    fn bundle_zoom_step() -> f64 {
        use crate::interpreter::workspace::Workspace;
        let ws = Workspace::load().expect("embedded workspace must parse");
        ws.data()
            .get("preferences")
            .and_then(|p| p.get("viewport"))
            .and_then(|v| v.get("zoom_step"))
            .and_then(|z| z.as_f64())
            .expect("preferences.viewport.zoom_step must exist in the bundle")
    }

    /// Minimal one-layer document for the VIEWPORT tools. They ignore
    /// document content entirely (they touch only view state), so an
    /// empty layer is enough; the fresh model starts at the identity
    /// view (zoom 1.0, offset 0,0). The viewport_w / viewport_h
    /// defaults are irrelevant here: the Zoom click passes real cursor
    /// anchor coords (event.x/y, never -1), so the "viewport center"
    /// branch in doc.zoom.apply is never taken.
    fn viewport_model() -> Model {
        let layer = Element::Layer(LayerElem {
            children: vec![],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        Model::new(
            Document {
                layers: vec![layer],
                selected_layer: 0,
                ..Document::default()
            },
            None,
        )
    }

    // ── Hand ───────────────────────────────────────────────────────

    #[test]
    fn hand_parity_drag_pans_view_offset_by_screen_delta() {
        let Some(mut tool) = hand_yaml_tool() else { return };
        let mut model = viewport_model();
        // Start from a NON-zero baseline offset so the test proves the
        // pan is `initial + delta`, not just `delta`.
        model.view_offset_x = 30.0;
        model.view_offset_y = -10.0;
        let before_doc = doc_json(&model);
        let z_before = model.zoom_level;

        // Press at screen (100,100); drag to (160,135).
        //   delta = (160-100, 135-100) = (+60, +35)
        // doc.pan.apply: off = initial + delta (SAME sign), so
        //   off_x = 30 + 60 = 90
        //   off_y = -10 + 35 = 25
        tool.on_press(&mut model, 100.0, 100.0, false, false);
        tool.on_move(&mut model, 160.0, 135.0, false, false, true);

        assert!(
            (model.view_offset_x - 90.0).abs() < 1e-9,
            "pan must shift view_offset_x by the +60 screen delta from \
             the initial 30 to 90, got {}",
            model.view_offset_x,
        );
        assert!(
            (model.view_offset_y - 25.0).abs() < 1e-9,
            "pan must shift view_offset_y by the +35 screen delta from \
             the initial -10 to 25, got {}",
            model.view_offset_y,
        );
        // The pan must touch ONLY the offset — zoom and document stay put.
        assert!(
            (model.zoom_level - z_before).abs() < 1e-9,
            "a Hand pan must not change zoom_level",
        );
        assert_eq!(doc_json(&model), before_doc, "a Hand pan must not mutate the document");
        assert!(!model.can_undo(), "a view-only pan must leave no undo step");

        // Idempotency: a SECOND move to the same cursor recomputes from
        // press+initial, so the offset is identical (not doubled).
        tool.on_move(&mut model, 160.0, 135.0, false, false, true);
        assert!(
            (model.view_offset_x - 90.0).abs() < 1e-9
                && (model.view_offset_y - 25.0).abs() < 1e-9,
            "doc.pan.apply must be idempotent: re-issuing the same cursor \
             must not accumulate, got ({}, {})",
            model.view_offset_x, model.view_offset_y,
        );
    }

    #[test]
    fn hand_parity_escape_mid_pan_restores_initial_offset() {
        let Some(mut tool) = hand_yaml_tool() else { return };
        let mut model = viewport_model();
        model.view_offset_x = 30.0;
        model.view_offset_y = -10.0;
        let off_x0 = model.view_offset_x;
        let off_y0 = model.view_offset_y;
        let before_doc = doc_json(&model);

        // Begin the SAME pan proven to move the view in the drag case,
        // but press Escape BEFORE the next event. Escape's on_keydown
        // restores the pre-drag offset (initial_offx/offy) via
        // doc.zoom.set_full and sets mode back to idle.
        tool.on_press(&mut model, 100.0, 100.0, false, false);
        tool.on_move(&mut model, 160.0, 135.0, false, false, true);
        // Mid-pan the view IS shifted (90, 25) — same as the drag case.
        assert!(
            (model.view_offset_x - 90.0).abs() < 1e-9
                && (model.view_offset_y - 25.0).abs() < 1e-9,
            "precondition: mid-pan offset must be the moved (90,25), got \
             ({}, {})",
            model.view_offset_x, model.view_offset_y,
        );

        tool.on_key_event(&mut model, "Escape", KeyMods::default());

        assert!(
            (model.view_offset_x - off_x0).abs() < 1e-9
                && (model.view_offset_y - off_y0).abs() < 1e-9,
            "Escape mid-pan must restore the initial offset ({off_x0}, \
             {off_y0}), got ({}, {})",
            model.view_offset_x, model.view_offset_y,
        );

        // A subsequent mousemove must NOT re-pan: Escape set mode=idle,
        // so the on_mousemove `mode == 'panning'` guard now fails.
        tool.on_move(&mut model, 300.0, 300.0, false, false, true);
        assert!(
            (model.view_offset_x - off_x0).abs() < 1e-9
                && (model.view_offset_y - off_y0).abs() < 1e-9,
            "after Escape (mode idle) a further move must not re-pan, got \
             ({}, {})",
            model.view_offset_x, model.view_offset_y,
        );
        assert_eq!(doc_json(&model), before_doc, "an escaped pan must not mutate the document");
        assert!(!model.can_undo(), "an escaped pan must leave no undo step");
    }

    #[test]
    fn hand_parity_mode_idle_panning_idle_lifecycle() {
        let Some(mut tool) = hand_yaml_tool() else { return };
        let mut model = viewport_model();

        // Helper to read tool.hand.mode out of the tool's own store.
        let read_mode = |t: &YamlTool| -> String {
            t.store
                .eval_context()
                .get("tool")
                .and_then(|x| x.get("hand"))
                .and_then(|h| h.get("mode"))
                .and_then(|m| m.as_str())
                .map(String::from)
                .unwrap_or_default()
        };

        // on_enter resets to idle.
        tool.activate(&mut model);
        assert_eq!(read_mode(&tool), "idle", "mode must start idle after activate");

        // mousedown => panning.
        tool.on_press(&mut model, 100.0, 100.0, false, false);
        assert_eq!(read_mode(&tool), "panning", "mousedown must enter panning");

        // mouseup => idle.
        tool.on_release(&mut model, 160.0, 135.0, false, false);
        assert_eq!(read_mode(&tool), "idle", "mouseup must return to idle");
    }

    // ── Zoom ───────────────────────────────────────────────────────

    #[test]
    fn zoom_parity_plain_click_zooms_in_by_zoom_step() {
        let Some(mut tool) = zoom_yaml_tool() else { return };
        let mut model = viewport_model();
        let before_doc = doc_json(&model);
        let step = bundle_zoom_step();
        // Sanity: the bundle ships the documented 1.2 step.
        assert!(
            (step - 1.2).abs() < 1e-9,
            "zoom.yaml/preferences must ship zoom_step 1.2, read {step}",
        );

        // Plain CLICK: press + release at the SAME screen point, no
        // intervening move => moved stays false => the not-moved branch
        // dispatches zoom_in anchored at the click.
        //   z_new   = 1.0 * 1.2 = 1.2
        //   anchor  = (200, 150) (screen)
        //   doc_a   = (200-0)/1, (150-0)/1 = (200, 150)
        //   off_new = anchor - doc_a*z_new = 200 - 200*1.2 = -40
        //                                    150 - 150*1.2 = -30
        tool.on_press(&mut model, 200.0, 150.0, false, false);
        tool.on_release(&mut model, 200.0, 150.0, false, false);

        let expected_zoom = 1.0 * step; // 1.2
        assert!(
            (model.zoom_level - expected_zoom).abs() < 1e-9,
            "a plain click must zoom IN to 1.0*{step} = {expected_zoom}, \
             got {}",
            model.zoom_level,
        );
        assert!(
            (model.view_offset_x - (-40.0)).abs() < 1e-9
                && (model.view_offset_y - (-30.0)).abs() < 1e-9,
            "click-zoom must recenter offset to (-40,-30) so screen \
             (200,150) stays glued to its doc point, got ({}, {})",
            model.view_offset_x, model.view_offset_y,
        );
        // The clicked SCREEN point maps to the SAME doc point before and
        // after the zoom — the invariant the recenter exists to keep.
        let doc_before = (200.0 - 0.0) / 1.0; // = 200
        let doc_after = (200.0 - model.view_offset_x) / model.zoom_level;
        assert!(
            (doc_after - doc_before).abs() < 1e-9,
            "the clicked screen x must map to the same doc x (={doc_before}) \
             after the zoom, got {doc_after}",
        );
        assert_eq!(doc_json(&model), before_doc, "a zoom click must not mutate the document");
        assert!(!model.can_undo(), "a view-only zoom must leave no undo step");
    }

    #[test]
    fn zoom_parity_alt_click_zooms_out() {
        let Some(mut tool) = zoom_yaml_tool() else { return };
        let mut model = viewport_model();
        let before_doc = doc_json(&model);
        let step = bundle_zoom_step();

        // ALT-click (alt = the LAST bool arg of the seam). alt_at_press
        // latches true on mousedown, so the not-moved branch dispatches
        // zoom_OUT with factor 1/step.
        //   z_new   = 1.0 * (1/1.2) = 0.833333…
        //   anchor  = (200, 150)
        //   off_new = 200 - 200*z_new ; 150 - 150*z_new
        tool.on_press(&mut model, 200.0, 150.0, false, true);
        tool.on_release(&mut model, 200.0, 150.0, false, true);

        let expected_zoom = 1.0 / step; // 0.83333…
        assert!(
            (model.zoom_level - expected_zoom).abs() < 1e-9,
            "an Alt-click must zoom OUT to 1.0/{step} = {expected_zoom}, \
             got {}",
            model.zoom_level,
        );
        assert!(
            model.zoom_level < 1.0,
            "Alt-click must DECREASE zoom below 1.0, got {}",
            model.zoom_level,
        );
        let expected_off_x = 200.0 - 200.0 * expected_zoom;
        let expected_off_y = 150.0 - 150.0 * expected_zoom;
        assert!(
            (model.view_offset_x - expected_off_x).abs() < 1e-9
                && (model.view_offset_y - expected_off_y).abs() < 1e-9,
            "Alt-click recenter must put offset at ({expected_off_x}, \
             {expected_off_y}), got ({}, {})",
            model.view_offset_x, model.view_offset_y,
        );
        // Same screen->doc invariant under zoom-out.
        let doc_after = (200.0 - model.view_offset_x) / model.zoom_level;
        assert!(
            (doc_after - 200.0).abs() < 1e-9,
            "the clicked screen x must still map to doc 200 after zoom-out, \
             got {doc_after}",
        );
        assert_eq!(doc_json(&model), before_doc, "an Alt zoom click must not mutate the document");
        assert!(!model.can_undo(), "a view-only zoom must leave no undo step");
    }

    #[test]
    fn zoom_parity_escape_mid_scrubby_drag_restores_initial_view() {
        let Some(mut tool) = zoom_yaml_tool() else { return };
        let mut model = viewport_model();
        // Non-identity starting view so the restore target is distinctive.
        model.zoom_level = 2.0;
        model.view_offset_x = 15.0;
        model.view_offset_y = 25.0;
        let z0 = model.zoom_level;
        let off_x0 = model.view_offset_x;
        let off_y0 = model.view_offset_y;
        let before_doc = doc_json(&model);

        // Scrubby is on by default in the bundle, so a horizontal drag
        // past the 4px threshold applies a continuous scrubby zoom on
        // each move. Press captures the initial snapshot; the move
        // (>4px in x) flips moved=true and writes a NEW zoom/offset.
        tool.on_press(&mut model, 100.0, 100.0, false, false);
        tool.on_move(&mut model, 180.0, 100.0, false, false, true);

        // Precondition: the scrubby move actually CHANGED the view (so
        // the Escape restore is non-vacuous).
        assert!(
            (model.zoom_level - z0).abs() > 1e-6,
            "precondition: a >4px scrubby drag must change zoom from {z0}, \
             got {}",
            model.zoom_level,
        );

        // Escape mid-drag: zoom.yaml restores the pre-drag snapshot
        // (initial_zoom/offx/offy) via doc.zoom.set_full and idles.
        tool.on_key_event(&mut model, "Escape", KeyMods::default());

        assert!(
            (model.zoom_level - z0).abs() < 1e-9
                && (model.view_offset_x - off_x0).abs() < 1e-9
                && (model.view_offset_y - off_y0).abs() < 1e-9,
            "Escape mid-scrubby must restore the pre-drag view (z={z0}, \
             off=({off_x0},{off_y0})), got (z={}, off=({},{}))",
            model.zoom_level, model.view_offset_x, model.view_offset_y,
        );

        // After Escape (mode idle) a further move must NOT re-zoom.
        tool.on_move(&mut model, 300.0, 100.0, false, false, true);
        assert!(
            (model.zoom_level - z0).abs() < 1e-9,
            "after Escape (mode idle) a further move must not re-zoom, got {}",
            model.zoom_level,
        );
        assert_eq!(doc_json(&model), before_doc, "an escaped zoom must not mutate the document");
        assert!(!model.can_undo(), "an escaped zoom must leave no undo step");
    }

    #[test]
    fn zoom_parity_subthreshold_drag_is_a_click() {
        // A press + tiny move (<=4px) + release is NOT a drag: moved
        // stays false, so mouseup takes the click branch and zooms IN
        // by zoom_step. Proves the 4px click-vs-drag threshold and that
        // scrubby did NOT fire on the sub-threshold move.
        let Some(mut tool) = zoom_yaml_tool() else { return };
        let mut model = viewport_model();
        let step = bundle_zoom_step();

        tool.on_press(&mut model, 200.0, 150.0, false, false);
        // 3px in x, 0 in y — both within the >4px gate, so moved stays
        // false and no scrubby zoom is written on the move.
        tool.on_move(&mut model, 203.0, 150.0, false, false, true);
        assert!(
            (model.zoom_level - 1.0).abs() < 1e-9,
            "a sub-threshold move must NOT scrubby-zoom; zoom must still \
             be 1.0, got {}",
            model.zoom_level,
        );

        tool.on_release(&mut model, 203.0, 150.0, false, false);
        // Release takes the click branch => zoom IN by step. Anchor is
        // the RELEASE point (203,150): off_x = 203 - 203*1.2.
        assert!(
            (model.zoom_level - step).abs() < 1e-9,
            "a sub-threshold gesture must commit as a click-zoom to {step}, \
             got {}",
            model.zoom_level,
        );
        let expected_off_x = 203.0 - 203.0 * step;
        assert!(
            (model.view_offset_x - expected_off_x).abs() < 1e-9,
            "click-zoom anchor must be the release point (203): off_x = \
             {expected_off_x}, got {}",
            model.view_offset_x,
        );
        assert!(!model.can_undo(), "a view-only zoom must leave no undo step");
    }

    // ── Magic Wand gesture seam ─────────────────────────────────────
    //
    // The Magic Wand is a single-click tool: on_mousedown hit-tests the
    // cursor, and (on a hit) fires `doc.magic_wand.apply` with a mode
    // chosen from the modifier (plain=replace, Shift=add, Alt=subtract);
    // a click on empty space clears the selection. These tests DRIVE the
    // tool through the CanvasTool seam (on_press/on_release) — NOT the
    // doc.magic_wand.apply effect directly — so they prove the YAML wiring
    // (hit_test → seed path → mode selection) end to end. The effect
    // itself is pinned separately by the doc.magic_wand.apply tests in
    // effects.rs; here we own the seam.
    //
    // The fixture is the same three-rect model the effect tests use
    // (red @[0,0], red @[0,1], blue @[0,2]); hit_test resolves against
    // the registered document headlessly (YamlTool::dispatch registers
    // model.document() for the duration of each event — the same path the
    // selection-tool seam tests rely on). Rect bounds at the identity
    // view: [0,0]=(0,0,10,10), [0,1]=(20,0,10,10), [0,2]=(40,0,10,10), so
    // screen (5,5)/(25,5)/(45,5) hit rects 0/1/2 and (100,100) is empty.
    //
    // ── LIVE BUG found + fixed ──
    // The wand config (state.magic_wand_* — tolerance, match-by toggles)
    // is APP-LEVEL state. doc.magic_wand.apply reads it via eval_expr
    // against the tool's own StateStore. But the production bridge
    // (CanvasTool::sync_global_state, fed by build_tool_state_map) only
    // copies keys listed in BRIDGED_STATE_KEYS into the tool store, and
    // the nine magic_wand_* keys were NOT in that allowlist. So the LIVE
    // wand always fell back to MagicWandConfig::default() and silently
    // IGNORED every Magic Wand Panel adjustment (tighten the fill
    // tolerance, uncheck Fill Color → no effect on the next click). This
    // is the same self-contained-store disconnect the blob/paintbrush
    // fill bug had. Fix: the nine magic_wand_* keys were added to
    // BRIDGED_STATE_KEYS (above), so the live tool now honours the panel
    // AND the seam test below can seed a NON-default config through the
    // real bridge. The `..._respects_bridged_nondefault_config` case is
    // the regression gate: it routes magic_wand_fill_color=false through
    // sync_global_state and proves it changes the wand result — flip the
    // key back out of the allowlist and that test fails.

    /// Load the real Magic Wand tool from the embedded workspace bundle,
    /// the same path the running app uses.
    fn magic_wand_yaml_tool() -> Option<YamlTool> {
        use crate::interpreter::workspace::Workspace;
        let ws = Workspace::load()?;
        let spec = ws.data().get("tools")?.get("magic_wand")?;
        YamlTool::from_workspace_tool(spec)
    }

    /// Three rects in one layer — red @[0,0], red @[0,1], blue @[0,2] —
    /// each 10x10 with an identical 1pt black stroke. Mirrors the
    /// effect-level make_model_three_rects_red_red_blue() fixture so the
    /// seam tests pin the SAME geometry the effect tests assert against.
    fn magic_wand_seam_model() -> Model {
        use crate::geometry::element::Stroke;
        let red = Fill::new(Color::rgb(1.0, 0.0, 0.0));
        let blue = Fill::new(Color::rgb(0.0, 0.0, 1.0));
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
                std::rc::Rc::new(make(red.clone(), 0.0)),
                std::rc::Rc::new(make(red, 20.0)),
                std::rc::Rc::new(make(blue, 40.0)),
            ],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        Model::new(
            Document {
                layers: vec![layer],
                selected_layer: 0,
                selection: Vec::new(),
                ..Document::default()
            },
            None,
        )
    }

    /// The full default Magic Wand config as the workspace ships it,
    /// routed through the PRODUCTION bridge (sync_global_state) so the
    /// tool store carries it exactly as the live canvas would. Without
    /// this, the wand would still work only because MagicWandConfig::
    /// default() happens to agree with the workspace defaults — these
    /// tests seed explicitly so they remain meaningful if either drifts.
    fn seed_magic_wand_defaults(tool: &mut YamlTool) {
        use serde_json::json;
        let mut m = serde_json::Map::new();
        m.insert("magic_wand_fill_color".into(), json!(true));
        m.insert("magic_wand_fill_tolerance".into(), json!(32));
        m.insert("magic_wand_stroke_color".into(), json!(true));
        m.insert("magic_wand_stroke_tolerance".into(), json!(32));
        m.insert("magic_wand_stroke_weight".into(), json!(true));
        m.insert("magic_wand_stroke_weight_tolerance".into(), json!(5.0));
        m.insert("magic_wand_opacity".into(), json!(true));
        m.insert("magic_wand_opacity_tolerance".into(), json!(5));
        m.insert("magic_wand_blending_mode".into(), json!(false));
        tool.sync_global_state(&m);
    }

    /// Selected element paths as a set, for order-independent assertions.
    fn selection_paths(model: &Model) -> std::collections::HashSet<Vec<usize>> {
        model.document().selection.iter().map(|es| es.path.clone()).collect()
    }

    #[test]
    fn magic_wand_parity_click_red_selects_both_reds_not_blue() {
        let Some(mut tool) = magic_wand_yaml_tool() else { return };
        let mut model = magic_wand_seam_model();
        seed_magic_wand_defaults(&mut tool);

        // Plain click on the first red rect at screen (5,5) → replace.
        tool.on_press(&mut model, 5.0, 5.0, false, false);
        tool.on_release(&mut model, 5.0, 5.0, false, false);

        let paths = selection_paths(&model);
        assert!(paths.contains(&vec![0, 0]), "seed red [0,0] selected, got {:?}", paths);
        assert!(paths.contains(&vec![0, 1]), "matching red [0,1] selected, got {:?}", paths);
        assert!(!paths.contains(&vec![0, 2]), "blue [0,2] must NOT be selected, got {:?}", paths);
        assert_eq!(paths.len(), 2, "exactly the two reds, got {:?}", paths);
    }

    #[test]
    fn magic_wand_parity_click_blue_selects_only_blue() {
        let Some(mut tool) = magic_wand_yaml_tool() else { return };
        let mut model = magic_wand_seam_model();
        seed_magic_wand_defaults(&mut tool);

        // Plain click on the blue rect at screen (45,5) → replace.
        tool.on_press(&mut model, 45.0, 5.0, false, false);
        tool.on_release(&mut model, 45.0, 5.0, false, false);

        let paths = selection_paths(&model);
        assert_eq!(
            paths,
            std::collections::HashSet::from([vec![0, 2]]),
            "clicking blue selects ONLY blue [0,2] (no red matches), got {:?}",
            paths,
        );
    }

    #[test]
    fn magic_wand_parity_shift_click_unions_alt_click_subtracts() {
        let Some(mut tool) = magic_wand_yaml_tool() else { return };
        let mut model = magic_wand_seam_model();
        seed_magic_wand_defaults(&mut tool);

        // Pre-select the blue rect [0,2].
        Controller::set_selection(
            &mut model,
            vec![crate::document::document::ElementSelection::all(vec![0, 2])],
        );

        // Shift+click red [0,0] → ADD: {2} ∪ {0,1} = {0,1,2}.
        tool.on_press(&mut model, 5.0, 5.0, true, false);
        tool.on_release(&mut model, 5.0, 5.0, true, false);
        assert_eq!(
            selection_paths(&model),
            std::collections::HashSet::from([vec![0, 0], vec![0, 1], vec![0, 2]]),
            "Shift+click unions the wand result onto the existing selection",
        );

        // Alt+click red [0,0] → SUBTRACT the wand result {0,1}: leaves {2}.
        tool.on_press(&mut model, 5.0, 5.0, false, true);
        tool.on_release(&mut model, 5.0, 5.0, false, true);
        assert_eq!(
            selection_paths(&model),
            std::collections::HashSet::from([vec![0, 2]]),
            "Alt+click subtracts the wand result {{0,1}}, leaving blue {{2}}",
        );
    }

    #[test]
    fn magic_wand_parity_click_empty_clears_selection() {
        let Some(mut tool) = magic_wand_yaml_tool() else { return };
        let mut model = magic_wand_seam_model();
        seed_magic_wand_defaults(&mut tool);

        // Start with a non-empty selection.
        Controller::set_selection(
            &mut model,
            vec![crate::document::document::ElementSelection::all(vec![0, 1])],
        );
        assert!(!model.document().selection.is_empty());

        // Plain click on empty canvas (100,100) → selection cleared.
        tool.on_press(&mut model, 100.0, 100.0, false, false);
        tool.on_release(&mut model, 100.0, 100.0, false, false);
        assert!(
            model.document().selection.is_empty(),
            "plain click on empty canvas clears the selection, got {:?}",
            selection_paths(&model),
        );
    }

    #[test]
    fn magic_wand_parity_respects_bridged_nondefault_config() {
        // REGRESSION GATE for the live state-bridge fix. With Fill Color
        // turned OFF and only stroke/weight/opacity matching the seed, the
        // blue rect — which has the SAME 1pt black stroke and opacity as
        // the reds — now also matches, so a click on a red selects ALL
        // THREE rects. This non-default config only reaches the tool via
        // sync_global_state, and only because magic_wand_* is now in
        // BRIDGED_STATE_KEYS. Remove the key from the allowlist and the
        // config falls back to MagicWandConfig::default() (Fill ON) → the
        // blue stops matching → this assertion fails. That is the bridge
        // proof.
        let Some(mut tool) = magic_wand_yaml_tool() else { return };
        let mut model = magic_wand_seam_model();

        let mut m = serde_json::Map::new();
        m.insert("magic_wand_fill_color".into(), serde_json::json!(false));
        m.insert("magic_wand_fill_tolerance".into(), serde_json::json!(32));
        m.insert("magic_wand_stroke_color".into(), serde_json::json!(true));
        m.insert("magic_wand_stroke_tolerance".into(), serde_json::json!(32));
        m.insert("magic_wand_stroke_weight".into(), serde_json::json!(true));
        m.insert("magic_wand_stroke_weight_tolerance".into(), serde_json::json!(5.0));
        m.insert("magic_wand_opacity".into(), serde_json::json!(true));
        m.insert("magic_wand_opacity_tolerance".into(), serde_json::json!(5));
        m.insert("magic_wand_blending_mode".into(), serde_json::json!(false));
        tool.sync_global_state(&m);

        // Click red [0,0]. Fill is ignored, stroke+weight+opacity are
        // identical across all three rects → all three match.
        tool.on_press(&mut model, 5.0, 5.0, false, false);
        tool.on_release(&mut model, 5.0, 5.0, false, false);

        assert_eq!(
            selection_paths(&model),
            std::collections::HashSet::from([vec![0, 0], vec![0, 1], vec![0, 2]]),
            "with Fill Color OFF (bridged), the wand matches on shared \
             stroke/weight/opacity → all three rects; got {:?}",
            selection_paths(&model),
        );
    }

    #[test]
    fn magic_wand_row885_click_in_group_seeds_clicked_leaf() {
        let fixture: serde_json::Value = serde_json::from_str(
            include_str!(concat!("../../../test_fixtures/", "algorithms/selection_transformed_wrappers.json")),
        )
        .unwrap();
        let doc = crate::geometry::svg::svg_to_document(
            fixture["wand_group_click_svg"].as_str().unwrap(),
        );
        for c in fixture["wand_group_click_cases"].as_array().unwrap() {
            let name = c["name"].as_str().unwrap();
            let mut tool = magic_wand_yaml_tool().expect("magic_wand tool missing from workspace.json");
            let mut model = Model::new(doc.clone(), None);
            let initial: Vec<crate::document::document::ElementSelection> = c["initial_selection"]
                .as_array()
                .unwrap()
                .iter()
                .map(|arr| {
                    let p: Vec<usize> = arr.as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as usize).collect();
                    crate::document::document::ElementSelection::all(p)
                })
                .collect();
            if !initial.is_empty() {
                Controller::set_selection(&mut model, initial);
            }
            let all_off = c["all_criteria_off"].as_bool().unwrap();
            let mut m = serde_json::Map::new();
            m.insert("magic_wand_fill_color".into(), serde_json::json!(!all_off));
            m.insert("magic_wand_fill_tolerance".into(), serde_json::json!(32));
            m.insert("magic_wand_stroke_color".into(), serde_json::json!(!all_off));
            m.insert("magic_wand_stroke_tolerance".into(), serde_json::json!(32));
            m.insert("magic_wand_stroke_weight".into(), serde_json::json!(!all_off));
            m.insert("magic_wand_stroke_weight_tolerance".into(), serde_json::json!(5.0));
            m.insert("magic_wand_opacity".into(), serde_json::json!(!all_off));
            m.insert("magic_wand_opacity_tolerance".into(), serde_json::json!(5));
            m.insert("magic_wand_blending_mode".into(), serde_json::json!(false));
            tool.sync_global_state(&m);

            let x = c["x"].as_f64().unwrap();
            let y = c["y"].as_f64().unwrap();
            let shift = c["shift"].as_bool().unwrap();
            let alt = c["alt"].as_bool().unwrap();
            tool.on_press(&mut model, x, y, shift, alt);
            tool.on_release(&mut model, x, y, shift, alt);

            let mut got: Vec<Vec<usize>> = model.document().selection.iter().map(|es| es.path.clone()).collect();
            got.sort();
            let expect: Vec<Vec<usize>> = c["expect"]
                .as_array()
                .unwrap()
                .iter()
                .map(|arr| arr.as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as usize).collect())
                .collect();
            assert_eq!(got, expect, "row885 {name}: got {got:?}, want {expect:?}");
        }
    }

    // ── Eyedropper gesture seam ─────────────────────────────────────
    //
    // The Eyedropper is a single-click tool: on_mousedown hit-tests, and
    // (on a hit) fires `doc.eyedropper.sample` (plain) or
    // `doc.eyedropper.apply_loaded` (Alt). doc.eyedropper.sample snapshots
    // the source element's appearance into state.eyedropper_cache AND —
    // when the selection is non-empty — writes that appearance to every
    // eligible selected target. A click on empty space is a no-op.
    //
    // These tests DRIVE the tool through the CanvasTool seam, not the
    // effect directly. The cleanest mutation-provable assertion is the
    // document mutation: pre-select a target, click a coloured source,
    // and assert the target's fill becomes the source colour. The
    // eyedropper toggles (state.eyedropper_*) all default true and
    // EyedropperConfig::default() agrees, so the basic fill-copy path
    // needs no bridge seeding (unlike the Magic Wand config above) — the
    // cache write goes straight to the tool store and the config falls
    // back to all-on. The empty-space click is asserted to be a true
    // no-op (document unchanged, no undo step).
    //
    // Fixture: source rect [0,0] = green fill (0,0.6,0.2), target rect
    // [0,1] = empty fill, both at the identity view so screen (5,5) hits
    // the source and screen (21,5) hits the target's stroke.

    /// Load the real Eyedropper tool from the embedded workspace bundle.
    fn eyedropper_yaml_tool() -> Option<YamlTool> {
        use crate::interpreter::workspace::Workspace;
        let ws = Workspace::load()?;
        let spec = ws.data().get("tools")?.get("eyedropper")?;
        YamlTool::from_workspace_tool(spec)
    }

    /// The exact green the eyedropper fixture source carries. A distinctive
    /// non-primary colour so the apply assertion can't accidentally pass
    /// against a stray black/red default.
    fn eyedropper_source_color() -> Color {
        Color::rgb(0.0, 0.6, 0.2)
    }

    /// Two rects in one layer: source [0,0] green-filled, target [0,1]
    /// fill-less. Both 10x10 at the identity view, side by side.
    fn eyedropper_seam_model() -> Model {
        use crate::geometry::element::Stroke;
        let green = Fill::new(eyedropper_source_color());
        let stroke = Stroke::new(Color::BLACK, 1.0);
        let make = |fill: Option<Fill>, x: f64| Element::Rect(RectElem {
            x, y: 0.0, width: 10.0, height: 10.0,
            rx: 0.0, ry: 0.0,
            fill,
            stroke: Some(stroke.clone()),
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![
                std::rc::Rc::new(make(Some(green), 0.0)),
                std::rc::Rc::new(make(None, 20.0)),
            ],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps { name: Some("L".to_string()), ..Default::default() },
            color: None, prints: true,
        });
        Model::new(
            Document {
                layers: vec![layer],
                selected_layer: 0,
                selection: Vec::new(),
                ..Document::default()
            },
            None,
        )
    }

    #[test]
    fn eyedropper_parity_click_source_with_selection_copies_fill_to_target() {
        let Some(mut tool) = eyedropper_yaml_tool() else { return };
        let mut model = eyedropper_seam_model();

        // Pre-select the empty target [0,1]; the source [0,0] is clicked.
        Controller::set_selection(
            &mut model,
            vec![crate::document::document::ElementSelection::all(vec![0, 1])],
        );
        assert!(
            model.document().get_element(&vec![0, 1]).unwrap().fill().is_none(),
            "precondition: target starts with no fill",
        );

        // Plain click on the green source at screen (5,5) → sample, which
        // (selection non-empty) also writes the appearance to [0,1].
        tool.on_press(&mut model, 5.0, 5.0, false, false);
        tool.on_release(&mut model, 5.0, 5.0, false, false);

        let target = model.document().get_element(&vec![0, 1]).unwrap();
        let fill = target.fill().expect("target now carries the sampled fill");
        assert_eq!(
            fill.color,
            eyedropper_source_color(),
            "eyedropper sample must copy the EXACT source green (0,0.6,0.2) \
             into the selected target, got {:?}",
            fill.color,
        );
    }

    /// Bug 15: with Fill switched off in the options, the target keeps its own.
    #[test]
    fn eyedropper_leaves_what_its_options_switch_off() {
        for (on, filled) in [(true, true), (false, false)] {
            let mut tool = eyedropper_yaml_tool().expect("the tool");
            let mut model = eyedropper_seam_model();
            Controller::set_selection(
                &mut model, vec![crate::document::document::ElementSelection::all(vec![0, 1])]);
            tool.sync_global_state(serde_json::json!({"eyedropper_fill": on}).as_object().unwrap());
            tool.on_press(&mut model, 5.0, 5.0, false, false);
            tool.on_release(&mut model, 5.0, 5.0, false, false);
            let target = model.document().get_element(&vec![0, 1]).unwrap();
            assert_eq!(target.fill().is_some(), filled, "eyedropper_fill: {on}");
        }
    }

    #[test]
    fn eyedropper_parity_alt_click_applies_cached_color_to_target() {
        let Some(mut tool) = eyedropper_yaml_tool() else { return };
        let mut model = eyedropper_seam_model();

        // First, plain-click the source with NO selection → loads the
        // cache (and mutates nothing, since the selection is empty).
        tool.on_press(&mut model, 5.0, 5.0, false, false);
        tool.on_release(&mut model, 5.0, 5.0, false, false);
        assert!(
            model.document().get_element(&vec![0, 1]).unwrap().fill().is_none(),
            "a sample with no selection must not mutate other elements",
        );

        // Now Alt+click the empty target [0,1] ON ITS STROKE at screen
        // (21,5) → apply_loaded writes the cached green into the target.
        // The hit test hits painted geometry (SELECTION_TOOL.md § Hit
        // test: painted geometry), so the unfilled target's middle,
        // (25,5), is not a hit.
        tool.on_press(&mut model, 21.0, 5.0, false, true);
        tool.on_release(&mut model, 21.0, 5.0, false, true);

        let target = model.document().get_element(&vec![0, 1]).unwrap();
        let fill = target.fill().expect("apply_loaded wrote the cached fill");
        assert_eq!(
            fill.color,
            eyedropper_source_color(),
            "Alt+click must apply the cached green (0,0.6,0.2) to the target, \
             got {:?}",
            fill.color,
        );
    }

    #[test]
    fn eyedropper_parity_click_empty_is_a_noop() {
        let Some(mut tool) = eyedropper_yaml_tool() else { return };
        let mut model = eyedropper_seam_model();

        // Snapshot the document before the gesture for an exact-equality
        // no-op proof.
        let before = format!("{:?}", model.document().layers);

        // Plain click on empty canvas (100,100) → no hit → no-op.
        tool.on_press(&mut model, 100.0, 100.0, false, false);
        tool.on_release(&mut model, 100.0, 100.0, false, false);

        assert_eq!(
            format!("{:?}", model.document().layers),
            before,
            "a click on empty space must not mutate the document",
        );
        // The source fill is untouched; the target is still fill-less.
        assert_eq!(
            model.document().get_element(&vec![0, 0]).unwrap().fill().unwrap().color,
            eyedropper_source_color(),
        );
        assert!(
            model.document().get_element(&vec![0, 1]).unwrap().fill().is_none(),
            "target remains fill-less after an empty-space click",
        );
    }

    // ── Artboard gesture seam ───────────────────────────────────────
    //
    // The Artboard tool is a state machine (artboard.yaml: idle /
    // creating / moving_pending / moving / resizing /
    // duplicating_pending / duplicating). It reads NO app-level
    // state.* — every gesture decision comes from the cursor coords,
    // modifiers, and the document's artboard list — so no bridge
    // seeding is required (unlike the Magic Wand above).
    //
    // The events are SCREEN coords; the effects take the event's document
    // point. With the default identity view (zoom 1, offset 0) screen == doc,
    // so a press at screen (100,100) lands at doc (100,100); the gesture
    // corpus (`artboard_tool.json`) drives the same gestures at other views.
    // doc.artboard.probe_hit hit-tests against doc.artboards, which the
    // YamlTool seam registers headlessly (same doc-primitive
    // registration the other tools use). on_mousedown latches the hit
    // (empty → create; interior → move-pending; alt+interior →
    // duplicate-pending); on_mousemove past the 4 px threshold
    // promotes the *_pending mode, captures the document the drag starts
    // from, and applies the in-flight effect; on_mouseup commits.
    //
    // These tests DRIVE the tool through the CanvasTool press/move/
    // release seam (NOT the effects directly) and assert against the
    // document ARTBOARD LIST: model.document().artboards (each
    // Artboard has id, name, x, y, width, height — the fields asserted
    // here are x / y / width / height and the list length).
    //
    // RESIZE COVERAGE: probe_hit's resize-handle branch fires only when
    // the panel selection holds exactly one id. The tool runs on its own
    // store, which never holds it, so every host hands it the Artboards
    // panel's facts before each event (`set_document_facts`; the web's
    // canvas handlers and the engine's pointer route, 2026-10-16), and the
    // effect reads the call's `active_document` first. Until then a press
    // on a handle could not reach `resizing` through this seam or in any
    // app, and a press on the corner moved the artboard instead.

    /// Load the real Artboard tool from the embedded workspace bundle,
    /// the same path the running app uses.
    fn artboard_yaml_tool() -> Option<YamlTool> {
        use crate::interpreter::workspace::Workspace;
        let ws = Workspace::load()?;
        let spec = ws.data().get("tools")?.get("artboard")?;
        YamlTool::from_workspace_tool(spec)
    }

    /// A document with exactly ONE artboard "A" at (0,0) 200x200 and no
    /// document elements. The default Document seeds a Letter-sized
    /// artboard via ensure_artboards_invariant, so we clear and push
    /// our own to keep the geometry crisp (and the count assertions
    /// unambiguous). Identity view → screen coords == doc coords.
    fn model_with_one_artboard() -> Model {
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;
        let mut doc = Document::default();
        doc.artboards.clear();
        let mut a = Artboard::default_with_id("A".into());
        a.name = "Artboard A".into();
        a.x = 0.0;
        a.y = 0.0;
        a.width = 200.0;
        a.height = 200.0;
        doc.artboards.push(a);
        Model::new(doc, None)
    }

    /// The single artboard's (x, y, w, h) — id "A". Panics if absent so
    /// a vanished artboard fails loudly instead of silently skipping.
    fn artboard_a_rect(model: &Model) -> (f64, f64, f64, f64) {
        let a = model
            .document()
            .artboards
            .iter()
            .find(|ab| ab.id == "A")
            .expect("artboard A must still be present");
        (a.x, a.y, a.width, a.height)
    }

    #[test]
    fn artboard_parity_drag_a_handle_of_the_panel_selected_artboard_resizes_it() {
        let mut tool = artboard_yaml_tool().expect("the artboard tool is in the workspace");
        let drag = |tool: &mut YamlTool| {
            let mut model = model_with_one_artboard();
            tool.activate(&mut model);
            // The SE handle of A (200, 200), dragged to (250, 230).
            tool.on_press(&mut model, 200.0, 200.0, false, false);
            tool.on_move(&mut model, 250.0, 230.0, false, false, true);
            tool.on_release(&mut model, 250.0, 230.0, false, false);
            artboard_a_rect(&model)
        };
        tool.set_document_facts(&serde_json::json!({ "artboards_panel_selection_ids": ["A"] }));
        assert_eq!(drag(&mut tool), (0.0, 0.0, 250.0, 230.0), "the SE handle resizes; the NW corner stays");
        // The control: with no panel selection there are no handles, so the
        // same press is on the interior and the drag MOVES A.
        tool.set_document_facts(&serde_json::json!({ "artboards_panel_selection_ids": [] }));
        assert_eq!(drag(&mut tool), (50.0, 30.0, 200.0, 200.0), "no selection: the corner press moves A");
    }

    /// The Artboard tool's Delete with no artboard panel-selected falls through
    /// to `delete_selection` (ARTBOARD_TOOL.md §Delete), the reference-aware
    /// delete: a delete that would strand a live reference opens
    /// `delete_orphan_confirm` (taken from the tool's store by the host) and
    /// deletes nothing; otherwise it deletes.
    #[test]
    fn artboard_delete_falls_through_to_the_reference_aware_delete() {
        use crate::document::controller::Controller;
        use crate::document::test_fixture::{model_with, rect};
        let mut tool = artboard_yaml_tool().expect("the artboard tool is in the workspace");
        let mut model = model_with(vec![rect(0.0, 0.0, 10.0, 10.0), rect(20.0, 0.0, 10.0, 10.0)], &[0]);
        crate::workspace::menu_native::make_instance(&mut model);
        Controller::select_element(&mut model, &vec![0, 0]);
        tool.activate(&mut model);
        tool.set_document_facts(&serde_json::json!({ "artboards_panel_selection_ids": [] }));
        let before = model.document().layers[0].children().unwrap().len();
        tool.on_key(&mut model, "Delete");
        assert_eq!(model.document().layers[0].children().unwrap().len(), before, "nothing deleted yet");
        let (id, params) = tool.take_opened_dialog().expect("the orphan confirm opens");
        assert_eq!(id, "delete_orphan_confirm");
        assert_eq!(params.get("count"), Some(&serde_json::json!(1)));

        Controller::select_element(&mut model, &vec![0, 1]);
        tool.on_key(&mut model, "Delete");
        assert_eq!(model.document().layers[0].children().unwrap().len(), before - 1, "no orphan: deleted");
        assert!(tool.take_opened_dialog().is_none(), "and nothing asked");
    }

    /// Bug 41: a press of a drawing tool on a locked or hidden layer says so.
    #[test]
    fn a_press_where_nothing_can_be_drawn_says_so() {
        use crate::document::test_fixture::model_with;
        use crate::geometry::element::Visibility;
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        let ids = ["line", "rect", "ellipse", "polygon", "star", "rounded_rect", "pencil", "paintbrush", "blob_brush", "pen", "type", "type_on_path"];
        for id in ids {
            for (locked, visibility) in [(true, Visibility::Preview), (false, Visibility::Invisible), (false, Visibility::Preview)] {
                let mut tool: Box<dyn CanvasTool> = match id {
                    "type" => Box::new(crate::tools::type_tool::TypeTool::new()),
                    "type_on_path" => Box::new(crate::tools::type_on_path_tool::TypeOnPathTool::new()),
                    _ => Box::new(YamlTool::from_workspace_tool(&ws.data()["tools"][id]).expect(id)),
                };
                let mut model = model_with(vec![], &[]);
                let mut doc = model.document().clone();
                doc.layers[0].common_mut().locked = locked;
                doc.layers[0].common_mut().visibility = visibility;
                model.set_document_for_test(doc);
                tool.activate(&mut model);
                tool.on_press(&mut model, 60.0, 40.0, false, false);
                let opened = tool.take_opened_dialog().map(|(id, _)| id);
                let refused = locked || visibility == Visibility::Invisible;
                assert_eq!(opened.as_deref(), refused.then_some("drawing_refused_notice"), "{id}, locked: {locked}, {visibility:?}");
                assert!(tool.take_opened_dialog().is_none(), "{id}: handed over once");
            }
        }
    }

    /// The layer is locked while the pen has a path half made: the end of the
    /// path, however it comes, says why there is none.
    #[test]
    fn the_pen_says_that_its_layer_took_no_path() {
        use crate::document::test_fixture::model_with;
        type End = fn(&mut YamlTool, &mut Model);
        let ends: [(&str, End); 5] = [
            ("Enter", |t, m| { t.on_key(m, "Enter"); }),
            ("Escape", |t, m| { t.on_key(m, "Escape"); }),
            ("another tool", |t, m| t.deactivate(m)),
            ("closed", |t, m| t.on_press(m, 10.0, 10.0, false, false)),
            ("double click", |t, m| t.on_double_click(m, 90.0, 90.0)),
        ];
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        for (what, end) in ends {
            for locked in [true, false] {
                let mut tool = YamlTool::from_workspace_tool(&ws.data()["tools"]["pen"]).unwrap();
                let mut model = model_with(vec![], &[]);
                tool.activate(&mut model);
                for (x, y) in [(10.0, 10.0), (90.0, 10.0), (90.0, 90.0)] {
                    tool.on_press(&mut model, x, y, false, false);
                    tool.on_release(&mut model, x, y, false, false);
                }
                let mut doc = model.document().clone();
                doc.layers[0].common_mut().locked = locked;
                model.set_document_for_test(doc);
                end(&mut tool, &mut model);
                let opened = tool.take_opened_dialog().map(|(id, _)| id);
                assert_eq!(opened.as_deref(), locked.then_some("drawing_refused_notice"), "{what}, locked: {locked}");
                assert_eq!(model.document().layers[0].children().unwrap().len(), usize::from(!locked), "{what}, locked: {locked}");
            }
        }
    }

    /// Bug 17: an Alt+click hands the options dialog the clicked point, in the
    /// document's own coordinates at another zoom.
    #[test]
    fn an_alt_click_gives_the_transform_dialog_its_point() {
        use crate::document::test_fixture::{model_with, rect};
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        for id in ["scale", "rotate", "shear"] {
            let mut tool = YamlTool::from_workspace_tool(&ws.data()["tools"][id]).expect(id);
            let mut model = model_with(vec![rect(0.0, 0.0, 10.0, 10.0)], &[0]);
            model.zoom_level = 2.0;
            tool.on_press(&mut model, 60.0, 40.0, false, true);
            tool.on_release(&mut model, 60.0, 40.0, false, true);
            let (dialog, params) = tool.take_opened_dialog().expect("the options open");
            assert_eq!(dialog, format!("{id}_options"));
            assert_eq!((params["about_x"].as_f64(), params["about_y"].as_f64()), (Some(30.0), Some(20.0)), "{id}");
        }
    }

    /// Another tool chosen mid-drag (its letter pressed while the button is
    /// held) puts the document back, as Escape does. Until 2026-12-18 the
    /// half-finished move, resize or copy stayed, with no undo step.
    #[test]
    fn leaving_the_artboard_tool_mid_drag_puts_the_document_back() {
        let json = crate::geometry::test_json::document_to_test_json;
        for (what, press, alt) in [("move", (100.0, 100.0), false), ("resize", (200.0, 200.0), false), ("duplicate", (100.0, 100.0), true)] {
            let mut tool = artboard_yaml_tool().expect("the artboard tool is in the workspace");
            let mut model = model_with_one_artboard();
            let before = json(model.document());
            tool.activate(&mut model);
            tool.set_document_facts(&serde_json::json!({ "artboards_panel_selection_ids": ["A"] }));
            tool.on_press(&mut model, press.0, press.1, false, alt);
            tool.on_move(&mut model, press.0 + 50.0, press.1 + 30.0, false, alt, true);
            assert_ne!(json(model.document()), before, "{what}: the control, the drag was live");
            tool.deactivate(&mut model);
            assert_eq!(json(model.document()), before, "{what}: put back");
            assert!(!model.can_undo() && !model.is_modified(), "{what}: and no undo step");
            // The release that follows goes to the next tool; this one, entered again, starts clean.
            tool.activate(&mut model);
            tool.on_move(&mut model, 10.0, 10.0, false, false, false);
            assert_eq!(json(model.document()), before, "{what}: a hover after it changes nothing");
        }
    }

    /// §Cursor states: over a handle of the one selected artboard the cursor is
    /// that handle's, and a hover keeps no copy of the document (only a held
    /// press starts a drag). The hover read the selection from the tool's own
    /// store until 2026-12-18, so no app ever showed a resize cursor.
    #[test]
    fn hovering_an_artboard_handle_shows_its_resize_cursor() {
        let mut tool = artboard_yaml_tool().expect("the artboard tool is in the workspace");
        let mut model = model_with_one_artboard();
        tool.activate(&mut model);
        let mut at = |tool: &mut YamlTool, x: f64, y: f64| {
            tool.on_move(&mut model, x, y, false, false, false);
            assert!(!model.has_preview_snapshot(), "a hover at ({x}, {y}) kept the document");
            tool.cursor_css_override()
        };
        tool.set_document_facts(&serde_json::json!({ "artboards_panel_selection_ids": ["A"] }));
        for (x, y, cursor) in [(200.0, 200.0, "nwse-resize"), (200.0, 100.0, "ew-resize"), (100.0, 0.0, "ns-resize"),
                               (0.0, 200.0, "nesw-resize"), (100.0, 100.0, "move"), (400.0, 400.0, "crosshair")] {
            assert_eq!(at(&mut tool, x, y).as_deref(), Some(cursor), "at ({x}, {y})");
        }
        // The control: not selected, no handles.
        tool.set_document_facts(&serde_json::json!({ "artboards_panel_selection_ids": [] }));
        assert_eq!(at(&mut tool, 200.0, 200.0).as_deref(), Some("move"), "no selection: the corner is the interior");
    }

    #[test]
    fn artboard_parity_drag_empty_space_creates_artboard() {
        let Some(mut tool) = artboard_yaml_tool() else { return };
        let mut model = model_with_one_artboard();
        tool.activate(&mut model);
        assert_eq!(model.document().artboards.len(), 1, "precondition: one artboard");

        // Press in EMPTY space at screen (300,300) — well clear of the
        // 0..200 artboard — then drag to (450,420) (past the 4 px
        // threshold) and release. create_commit builds the rect from
        // press → release: x = min(300,450)=300, y = min(300,420)=300,
        // w = |300-450| = 150, h = |300-420| = 120.
        tool.on_press(&mut model, 300.0, 300.0, false, false);
        tool.on_move(&mut model, 450.0, 420.0, false, false, true);
        tool.on_release(&mut model, 450.0, 420.0, false, false);

        let abs = &model.document().artboards;
        assert_eq!(
            abs.len(),
            2,
            "drag-to-create in empty space adds exactly one artboard, got {}",
            abs.len(),
        );
        // The original "A" is untouched; the new one carries the drag
        // bounds. Find the non-A artboard.
        let created = abs
            .iter()
            .find(|ab| ab.id != "A")
            .expect("the newly created artboard");
        assert_eq!(
            (created.x, created.y, created.width, created.height),
            (300.0, 300.0, 150.0, 120.0),
            "created artboard rect must equal the integer-rounded drag bounds \
             (x300 y300 w150 h120), got {:?}",
            (created.x, created.y, created.width, created.height),
        );
        // Original "A" is unchanged.
        assert_eq!(
            artboard_a_rect(&model),
            (0.0, 0.0, 200.0, 200.0),
            "the pre-existing artboard A is untouched by a create gesture",
        );
    }

    #[test]
    fn artboard_parity_drag_interior_moves_artboard() {
        let Some(mut tool) = artboard_yaml_tool() else { return };
        let mut model = model_with_one_artboard();
        tool.activate(&mut model);

        // Press INSIDE artboard A at screen (100,100) → moving_pending
        // (probe_hit latches hit_artboard_id = "A"). Drag by (+50,+30)
        // to (150,130) past threshold → moving + move_apply. Release →
        // move_commit (integer rounding). move_apply / move_commit fall
        // back to hit_artboard_id when panel-selection is empty, so the
        // single-artboard move works end-to-end through the seam.
        tool.on_press(&mut model, 100.0, 100.0, false, false);
        tool.on_move(&mut model, 150.0, 130.0, false, false, true);
        tool.on_release(&mut model, 150.0, 130.0, false, false);

        assert_eq!(
            model.document().artboards.len(),
            1,
            "a move must not change the artboard count",
        );
        assert_eq!(
            artboard_a_rect(&model),
            (50.0, 30.0, 200.0, 200.0),
            "artboard A shifts by exactly the drag delta (+50,+30); size \
             unchanged, got {:?}",
            artboard_a_rect(&model),
        );
    }

    #[test]
    fn artboard_parity_alt_drag_interior_duplicates_artboard() {
        let Some(mut tool) = artboard_yaml_tool() else { return };
        let mut model = model_with_one_artboard();
        tool.activate(&mut model);
        assert_eq!(model.document().artboards.len(), 1, "precondition: one artboard");

        // ALT-press inside A at (100,100) → duplicating_pending. Drag by
        // (+60,+40) past threshold → duplicate_init mints the copy's id,
        // then duplicate_apply / duplicate_commit draw the COPY at the
        // drag's displacement. The source A stays put, and stays put when
        // it is panel-selected too, as every app's press leaves it: the
        // engine moved the SELECTED artboard here until 2026-12-18, and
        // this test could not see it because it handed the tool no facts.
        tool.set_document_facts(&serde_json::json!({ "artboards_panel_selection_ids": ["A"] }));
        tool.on_press(&mut model, 100.0, 100.0, false, true);
        tool.on_move(&mut model, 160.0, 140.0, false, true, true);
        tool.on_release(&mut model, 160.0, 140.0, false, true);

        let abs = &model.document().artboards;
        assert_eq!(
            abs.len(),
            2,
            "alt-drag duplicates: count grows by exactly one, got {}",
            abs.len(),
        );
        // Source "A" is unmoved.
        assert_eq!(
            artboard_a_rect(&model),
            (0.0, 0.0, 200.0, 200.0),
            "the source artboard A stays at its origin during an alt-drag \
             duplicate, got {:?}",
            artboard_a_rect(&model),
        );
        // The copy carries A's size, shifted by the drag delta (+60,+40).
        let copy = abs
            .iter()
            .find(|ab| ab.id != "A")
            .expect("the duplicate artboard");
        assert_eq!(
            (copy.x, copy.y, copy.width, copy.height),
            (60.0, 40.0, 200.0, 200.0),
            "the duplicate lands at A + drag delta with A's dimensions, got {:?}",
            (copy.x, copy.y, copy.width, copy.height),
        );
    }

    #[test]
    fn artboard_parity_press_release_no_drag_is_a_noop() {
        let Some(mut tool) = artboard_yaml_tool() else { return };
        let mut model = model_with_one_artboard();
        tool.activate(&mut model);

        // Snapshot the artboard list before the gesture for an exact
        // no-op proof.
        let before = format!("{:?}", model.document().artboards);

        // Press inside A then release with NO intervening move — a
        // sub-threshold click. `moved` stays false, so on_mouseup's
        // mode-guarded commit arms never fire: no move, no create, no
        // duplicate, no new artboard.
        tool.on_press(&mut model, 100.0, 100.0, false, false);
        tool.on_release(&mut model, 100.0, 100.0, false, false);

        assert_eq!(
            model.document().artboards.len(),
            1,
            "a sub-threshold click must not add or remove an artboard",
        );
        assert_eq!(
            format!("{:?}", model.document().artboards),
            before,
            "a press+release with no drag leaves the artboard list byte-identical",
        );

        // Same for a press on EMPTY canvas with no drag — creating mode
        // is latched but the sub-threshold mouseup commits nothing.
        let before_empty = format!("{:?}", model.document().artboards);
        tool.on_press(&mut model, 400.0, 400.0, false, false);
        tool.on_release(&mut model, 400.0, 400.0, false, false);
        assert_eq!(
            format!("{:?}", model.document().artboards),
            before_empty,
            "a sub-threshold click on empty canvas creates nothing",
        );
    }

    #[test]
    fn row528_cursor_states_table_and_web_shell_mapping() {
        let raw = include_str!(concat!("../../../test_fixtures/", "cursor_states/cursor_states.json"));
        let fixture: serde_json::Value = serde_json::from_str(raw).expect("valid cursor_states.json");

        let rows = fixture["tool_states"].as_array().expect("tool_states array");
        assert!(rows.len() >= 35);
        for row in rows {
            let id = row["id"].as_str().expect("id");
            let tool = row["tool"].as_str().expect("tool");
            let spec_cursor = row["spec_cursor"].as_str();
            let expected = row["expected"].as_str().expect("expected");
            let got = cursor_for_yaml_tool_state(tool, spec_cursor, row.get("state"));
            assert_eq!(
                got.as_deref(),
                Some(expected),
                "cursor_states.json row {id}: expected {expected:?}, got {got:?}"
            );
            assert_eq!(
                canonical_cursor_token(tool, got.as_deref()),
                expected,
                "canonical_cursor_token must preserve {id}'s token {expected:?}"
            );
        }

        let shells = fixture["shell_mappings"].as_object().expect("shell_mappings object");
        assert!(shells.len() >= 20);
        for (token, entry) in shells {
            let expected_web = entry["web"].as_str().expect("web string");
            let got_css = yaml_cursor_to_css(token);
            if expected_web == "custom_svg" {
                assert!(
                    got_css.starts_with("url(\"data:image/svg+xml"),
                    "web cursor for {token:?} should be an inline SVG data URL, got {got_css:?}"
                );
            } else {
                assert_eq!(
                    got_css, expected_web,
                    "web cursor for {token:?}: expected {expected_web:?}, got {got_css:?}"
                );
            }
        }
    }

    /// The Gradient tool's pointer in a person's hands: a crosshair, over a
    /// handle the open hand, on one the closed hand, and the crosshair again
    /// beside it. Swift: `theGradientToolsPointerGrabsOverAHandle`.
    #[test]
    fn the_gradient_tools_pointer_grabs_over_a_handle() {
        let svg = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../test_fixtures/svg/gradient_tool_setup.svg")).unwrap();
        let mut model = Model::new(crate::geometry::svg::svg_to_document(&svg), None);
        crate::document::controller::Controller::select_element(&mut model, &vec![0, 0]);
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        let mut tool = YamlTool::from_workspace_tool(ws.data().pointer("/tools/gradient").unwrap()).unwrap();
        tool.activate(&mut model);
        let is = |t: &YamlTool, want: &str| assert_eq!(t.cursor_css_override().as_deref(), Some(want));
        is(&tool, "crosshair");
        tool.on_move(&mut model, 97.5, 52.5, false, false, false);
        is(&tool, "grab");
        tool.on_press(&mut model, 97.5, 52.5, false, false);
        is(&tool, "grabbing");
        tool.on_move(&mut model, 60.0, 12.5, false, false, true);
        is(&tool, "grabbing");
        tool.on_release(&mut model, 60.0, 12.5, false, false);
        is(&tool, "grab");
        tool.on_move(&mut model, 5.0, 5.0, false, false, false);
        is(&tool, "crosshair");
        tool.on_press(&mut model, 5.0, 5.0, false, false);
        tool.on_move(&mut model, 30.0, 5.0, false, false, true);
        is(&tool, "crosshair");
    }

    #[test]
    fn row529_update_while_dragging_off_live_frames_change_no_document() {
        use crate::geometry::element::{CommonProps, Element, RectElem};
        use crate::geometry::test_json::document_to_test_json;
        use std::rc::Rc;

        let Some(mut tool) = artboard_yaml_tool() else { return };
        let mut model = model_with_one_artboard();
        // Add a contained rect and set update_while_dragging = false.
        let mut doc = model.document().clone();
        doc.artboard_options.update_while_dragging = false;
        if let Element::Layer(ref mut le) = doc.layers[0] {
            le.children.push(Rc::new(Element::Rect(RectElem {
                common: CommonProps::default(),
                x: 20.0,
                y: 20.0,
                width: 40.0,
                height: 40.0,
                rx: 0.0,
                ry: 0.0,
                fill: None,
                fill_gradient: None,
                stroke: None,
                stroke_gradient: None,
            })));
        }
        model.with_txn(|m| m.set_document(doc));
        tool.activate(&mut model);
        tool.set_document_facts(&serde_json::json!({
            "artboards_panel_selection_ids": ["A"],
        }));

        let before = document_to_test_json(model.document());

        // 1. Move: live frame must leave document completely unchanged; outline
        //    preview draws at the in-flight rect (60, 40, 200, 200); release commits.
        tool.on_press(&mut model, 100.0, 100.0, false, false);
        tool.on_move(&mut model, 160.0, 140.0, false, false, true);
        assert_eq!(
            document_to_test_json(model.document()),
            before,
            "move live frame with update_while_dragging=false must not write the document",
        );
        {
            use crate::painter::overlay_ctx::OverlayCtx;
            use crate::painter::recording::RecordingPainter;
            let mut rec = RecordingPainter::new();
            let mut octx = OverlayCtx::new(&mut rec);
            tool.draw_overlay(&model, &mut octx);
            let json = rec.to_canonical_json();
            assert!(
                json.contains("\"x\": 60") && json.contains("\"y\": 40") && json.contains("\"w\": 200"),
                "outline preview must stroke the in-flight moved rect (60,40,200,200), got:\n{json}"
            );
        }
        tool.on_release(&mut model, 160.0, 140.0, false, false);
        assert_eq!(artboard_a_rect(&model), (60.0, 40.0, 200.0, 200.0));
        model.undo();
        assert_eq!(document_to_test_json(model.document()), before);

        // 2. Resize (SE corner at 200,200): live frame unchanged; release commits.
        tool.on_press(&mut model, 200.0, 200.0, false, false);
        tool.on_move(&mut model, 260.0, 250.0, false, false, true);
        assert_eq!(
            document_to_test_json(model.document()),
            before,
            "resize live frame with update_while_dragging=false must not write the document",
        );
        tool.on_release(&mut model, 260.0, 250.0, false, false);
        assert_eq!(artboard_a_rect(&model), (0.0, 0.0, 260.0, 250.0));
        model.undo();
        assert_eq!(document_to_test_json(model.document()), before);

        // 3. Alt-drag duplicate: live frame unchanged; release commits copy.
        tool.on_press(&mut model, 100.0, 100.0, false, true);
        tool.on_move(&mut model, 160.0, 140.0, false, true, true);
        assert_eq!(
            document_to_test_json(model.document()),
            before,
            "duplicate live frame with update_while_dragging=false must not write the document",
        );
        tool.on_release(&mut model, 160.0, 140.0, false, true);
        assert_eq!(model.document().artboards.len(), 2);
        let copy = &model.document().artboards[1];
        assert_eq!((copy.x, copy.y, copy.width, copy.height), (60.0, 40.0, 200.0, 200.0));
        model.undo();
        assert_eq!(document_to_test_json(model.document()), before);

        // 4. Control: with update_while_dragging=true, live move writes immediately.
        let mut doc_on = model.document().clone();
        doc_on.artboard_options.update_while_dragging = true;
        model.with_txn(|m| m.set_document(doc_on));
        tool.on_press(&mut model, 100.0, 100.0, false, false);
        tool.on_move(&mut model, 160.0, 140.0, false, false, true);
        assert_eq!(
            artboard_a_rect(&model),
            (60.0, 40.0, 200.0, 200.0),
            "control: update_while_dragging=true still writes on live move",
        );
        tool.on_release(&mut model, 160.0, 140.0, false, false);
    }

    #[test]
    fn row529_outline_preview_tracks_move_duplicate_and_resize() {
        use crate::document::artboard::Artboard;
        use crate::document::document::Document;

        let mut doc = Document::default();
        doc.artboards.clear();
        let mut a = Artboard::default_with_id("A".into());
        a.x = 0.0; a.y = 0.0; a.width = 200.0; a.height = 200.0;
        let mut b = Artboard::default_with_id("B".into());
        b.x = 300.0; b.y = 0.0; b.width = 100.0; b.height = 100.0;
        doc.artboards.push(a);
        doc.artboards.push(b);

        // Single move
        assert_eq!(
            artboard_outline_preview_rects(&doc, "moving", "A", "", &["A".into()], "", (100.0, 100.0), (160.0, 140.0), false, false),
            vec![(60.0, 40.0, 200.0, 200.0)]
        );
        // Shift-constrained multi-select move (|dx|=60 > |dy|=20 -> dy=0)
        assert_eq!(
            artboard_outline_preview_rects(&doc, "moving", "A", "", &["A".into(), "B".into()], "", (100.0, 100.0), (160.0, 120.0), true, false),
            vec![(60.0, 0.0, 200.0, 200.0), (360.0, 0.0, 100.0, 100.0)]
        );
        // Duplicate: hit_id is the minted copy not yet in doc.artboards; resolves duplicate_source_id "A".
        assert_eq!(
            artboard_outline_preview_rects(&doc, "duplicating", "minted_copy_id", "A", &["A".into()], "", (100.0, 100.0), (160.0, 140.0), false, true),
            vec![(60.0, 40.0, 200.0, 200.0)]
        );
        // Resize SE corner to (260, 250)
        assert_eq!(
            artboard_outline_preview_rects(&doc, "resizing", "A", "", &["A".into()], "se", (200.0, 200.0), (260.0, 250.0), false, false),
            vec![(0.0, 0.0, 260.0, 250.0)]
        );
    }
}
