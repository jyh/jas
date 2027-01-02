//! The SHARED corpus replay functions — the single code path used by
//! BOTH the cross-language corpus runners (`cross_language_test.rs`
//! delegates here) and the recorder's record-stop fidelity check, so a
//! recording is verified through exactly the pipeline the corpus gate
//! replays it with. Also consumed by the `corpus_replay` bin, which
//! `scripts/ingest_recording.py` invokes to mint `*_expected.json`
//! goldens.
//!
//! No function here reads fixture FILES — setups are passed as SVG
//! content (the wasm fidelity path has no filesystem); the test-side
//! wrappers and the bin do the file I/O.
//!
//! # Why the `web` gate is per-function here
//!
//! Until 2026-07-31 the whole `recorder` module sat behind `feature = "web"`,
//! and this file went with it. Since this file IS the shared replay path, **the
//! gesture, action and key conformance corpora ran in exactly one build
//! configuration** — and exact functional equivalence across the active ports
//! is the prime directive, with those corpora as the instrument that enforces
//! it. D1 then put a sixth port on this same core.
//!
//! 332 lines, and the entire reason was two imports inside two function bodies:
//! `tools::tool::CanvasTool` (gesture replay drives a tool's pointer seam) and
//! `workspace::app_state` (action replay drives the app shell). The KEY path
//! touches neither — `resolve_key` is pure — so it had no reason to be gated at
//! all beyond its address.
//!
//! The gate is now on the gesture and action replay functions, which genuinely
//! need the frontend. Everything else, `canon_value` and the key path included,
//! builds and is tested natively.

use crate::document::model::Model;
use crate::geometry::svg::svg_to_document;
use crate::geometry::test_json::document_to_test_json;
use serde_json::Value;

#[cfg(feature = "web")]
/// Build the YamlTool for `tool_id` from the embedded workspace bundle
/// (`Workspace::load()`), the same path the running app uses.
pub fn build_gesture_tool(tool_id: &str) -> crate::tools::yaml_tool::YamlTool {
    let ws = crate::interpreter::workspace::Workspace::load()
        .expect("embedded workspace must parse");
    let spec_json = ws
        .data()
        .get("tools")
        .and_then(|t| t.get(tool_id))
        .unwrap_or_else(|| panic!("workspace declares no tool '{}'", tool_id));
    crate::tools::yaml_tool::YamlTool::from_workspace_tool(spec_json)
        .unwrap_or_else(|| panic!("tool spec '{}' failed to parse", tool_id))
}

/// Seed the per-tab VIEW STATE from a corpus case's optional `view`
/// block: `{zoom_level, view_offset_x, view_offset_y, viewport_w,
/// viewport_h}`, any subset, each key defaulting to whatever
/// `Model::new` produced (the identity view at the layout's default
/// viewport).
///
/// Why this exists (VIEWSEED, CORPUS_CENSUS.md §5.7): every corpus
/// runner in both ports built its Model at the IDENTITY view, and at
/// the identity view screen↔document conversion is algebraically the
/// identity — `(x - 0) / 1 == x`. So the multiply/divide-by-zoom half
/// of every tool, and every `doc.zoom.*` effect that reads the live
/// view, was untestable *by construction*, which is how three
/// coordinate-space bugs (path eraser, type-on-path, paintbrush) all
/// reached the live app before anyone saw them. A case that names a
/// `view` block runs off the identity and the conversion has to be
/// right.
///
/// Cases without the block are unaffected, so the seed is additive to
/// every existing fixture. Mirrors Swift's `seedCaseView`.
fn seed_case_view(model: &mut Model, tc: &Value) {
    let Some(view) = tc.get("view").and_then(|v| v.as_object()) else { return };
    let num = |k: &str| view.get(k).and_then(|v| v.as_f64());
    if let Some(v) = num("zoom_level") { model.zoom_level = v; }
    if let Some(v) = num("view_offset_x") { model.view_offset_x = v; }
    if let Some(v) = num("view_offset_y") { model.view_offset_y = v; }
    if let Some(v) = num("viewport_w") { model.viewport_w = v; }
    if let Some(v) = num("viewport_h") { model.viewport_h = v; }
}

#[cfg(feature = "web")]
/// Seed the case's optional `paint`, the fill and the stroke in hand (each as
/// the canonical test JSON writes it, null for none). Without the key a case
/// starts from a bare model: no fill, a black stroke of 1. Mirrors Swift's
/// `seedCasePaint`.
fn seed_case_paint(model: &mut Model, tc: &Value) {
    use crate::geometry::test_json::{parse_fill, parse_stroke};
    let Some(paint) = tc.get("paint") else { return };
    model.default_fill = parse_fill(&paint["fill"]);
    model.default_stroke = parse_stroke(&paint["stroke"]);
}

#[cfg(feature = "web")]
/// Seed the case's optional `selection` (a list of element paths, each
/// selected whole) before the tool activates. A tool that acts ON a
/// selection (rotate, scale, shear, smooth, the anchor tools) does
/// nothing without one, and an SVG cannot carry a selection, so before
/// this key such a tool had no gesture case at all (the YAML coverage
/// census, 2026-10-12). Cases without the key are unaffected. Mirrors
/// Swift's `seedCaseSelection`.
fn seed_case_selection(model: &mut Model, tc: &Value) {
    use crate::document::controller::Controller;
    use crate::document::document::ElementSelection;
    let Some(paths) = tc.get("selection").and_then(|v| v.as_array()) else { return };
    let sel = paths
        .iter()
        .map(|p| {
            ElementSelection::all(
                p.as_array()
                    .expect("selection entries are paths")
                    .iter()
                    .map(|i| i.as_u64().expect("path indices are integers") as usize)
                    .collect(),
            )
        })
        .collect();
    Controller::set_selection(model, sel);
}

#[cfg(feature = "web")]
/// Run a gesture case against `setup_svg` CONTENT and return the
/// resulting Model. Loads the setup into a Model (identity view unless
/// the case names a `view` block — see [`seed_case_view`]), builds the
/// tool from the workspace spec, activates it, then dispatches each
/// event through the CanvasTool seam — the corpus gesture runner,
/// verbatim (`cross_language_test.rs` calls this after resolving the
/// fixture's `setup_svg` file reference).
pub fn run_gesture_case(tc: &Value, setup_svg: &str) -> Model {
    run_gesture_case_on(tc, svg_to_document(setup_svg))
}

#[cfg(feature = "web")]
/// [`run_gesture_case`] from a setup DOCUMENT, for a case whose setup the SVG
/// codec cannot express (a hidden element: the reader sets every visibility to
/// the default). The corpus resolves a case's `setup_test_json` to this.
pub fn run_gesture_case_on(tc: &Value, doc: crate::document::document::Document) -> Model {
    use crate::tools::tool::CanvasTool;

    let mut model = Model::new(doc, None);
    // Before `activate`: a tool's on_enter may snapshot the view.
    seed_case_view(&mut model, tc);
    seed_case_paint(&mut model, tc);
    seed_case_selection(&mut model, tc);
    // Optional: the element whose mask is being edited.
    if let Some(path) = tc.get("editing_mask").and_then(|v| v.as_array()) {
        let path: Vec<usize> = path.iter().map(|i| i.as_u64().expect("path indices are integers") as usize).collect();
        // ... and whether it is isolated.
        model.mask_isolation_path = tc["mask_isolated"].as_bool().unwrap_or(false).then(|| path.clone());
        model.editing_target = crate::document::model::EditingTarget::Mask(path);
    }

    let tool_id = tc["tool"].as_str().unwrap();
    let mut tool = build_gesture_tool(tool_id);
    tool.activate(&mut model);

    // Optional `app_state` precondition: route the case's app-level
    // state (fill_color, blob_brush_*) through the SAME production
    // bridge the canvas uses (CanvasTool::sync_global_state in
    // workspace/app.rs), so the corpus exercises the real path. A
    // blob paint without this would commit fill=None (hollow).
    if let Some(app_state) = tc.get("app_state").and_then(|v| v.as_object()) {
        tool.sync_global_state(app_state);
    }

    // The action runner's deterministic id source, for the same reason: a
    // tool that mints (the Artboard tool's drag creates an artboard with an
    // id) otherwise draws platform entropy, so its golden changed on every
    // generation and no port could match it. No gesture case minted before
    // `artboard_drag` (2026-10-10). Cleared after the run.
    {
        use crate::document::artboard::set_test_id_rng;
        let mut counter: u32 = 0;
        set_test_id_rng(Some(Box::new(move || {
            let v = counter;
            counter = counter.wrapping_add(1);
            v
        })));
    }

    // The Artboards panel's selection and its anchor, as the web keeps them:
    // the canvas hands the tool both before every event and applies the tool's
    // panel writes after it (`workspace/app.rs`). Without them a click never
    // shows the resize handles, and an Alt-drag never meets a selected
    // artboard (2026-12-18, rows 523-525).
    let (mut selection, mut anchor) = (serde_json::json!([]), Value::Null);
    for ev in tc["events"].as_array().unwrap() {
        tool.set_document_facts(&serde_json::json!({
            "artboards_panel_selection_ids": selection, "artboards_panel_anchor": anchor,
        }));
        model.snapping = case_snapping(tc, ev);
        replay_event(&mut model, &mut tool, ev);
        for (panel, key, value) in tool.drain_pending_panel_writes() {
            match (panel.as_str(), key.as_str()) {
                ("artboards", "artboards_panel_selection") => selection = value,
                ("artboards", "panel_selection_anchor") => anchor = value,
                other => panic!("a tool wrote a panel key this runner does not hold: {other:?}"),
            }
        }
    }
    crate::document::artboard::set_test_id_rng(None);
    model
}

#[cfg(feature = "web")]
/// Smart Snapping for one event, as the shell says it before each: on in a case
/// with `snap` (`reach`, 8 without it, and `painted`), and not in an event with
/// `free`, where its key is held. Mirrors Swift's `caseSnapping`.
fn case_snapping(tc: &Value, ev: &Value) -> Option<crate::document::snap::Snapping> {
    let snap = tc.get("snap")?;
    let free = ev["free"].as_bool().unwrap_or(false);
    (!free).then(|| crate::document::snap::Snapping {
        reach: snap["reach"].as_f64().unwrap_or(8.0),
        painted: snap["painted"].as_bool().unwrap_or(false),
    })
}

#[cfg(feature = "web")]
/// One event of a gesture case: a key ([`replay_key`]) or a pointer event.
fn replay_event(model: &mut Model, tool: &mut crate::tools::yaml_tool::YamlTool, ev: &Value) {
    use crate::tools::tool::CanvasTool;
    // shift/alt default false; dragging defaults false.
    let shift = ev.get("shift").and_then(|v| v.as_bool()).unwrap_or(false);
    let alt = ev.get("alt").and_then(|v| v.as_bool()).unwrap_or(false);
    if ev["kind"].as_str() == Some("key") {
        replay_key(model, tool, ev);
        return;
    }
    let x = ev["x"].as_f64().unwrap();
    let y = ev["y"].as_f64().unwrap();
    match ev["kind"].as_str().unwrap() {
        "press" => tool.on_press(model, x, y, shift, alt),
        "move" => {
            let dragging = ev.get("dragging").and_then(|v| v.as_bool()).unwrap_or(false);
            tool.on_move(model, x, y, shift, alt, dragging)
        }
        "release" => tool.on_release(model, x, y, shift, alt),
        // An input script's double_click step (docs/TESTING.md section 6):
        // the tool's double-click handler only, as the web's dblclick.
        "double_click" => tool.on_double_click(model, x, y),
        other => panic!("unknown gesture event kind: {other:?}"),
    }
}

#[cfg(feature = "web")]
/// One KEY event of a gesture case (`{"kind": "key", "key": <name>, "ctrl":
/// b, "shift": b, "alt": b}`): an input script's key step at level 1
/// (docs/TESTING.md section 6). The key takes the ENGINE's order
/// ([`route_key`](crate::workspace::resolve_key::route_key), the one
/// `jas_key_event` runs), carried out on this case's model and tool.
fn replay_key(model: &mut Model, tool: &mut crate::tools::yaml_tool::YamlTool, ev: &Value) {
    use crate::tools::tool::{CanvasTool, KeyMods};
    use crate::workspace::resolve_key::{route_key, KeyRoute};
    let name = ev["key"].as_str().expect("a key event names its key");
    let b = |k: &str| ev.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let km = KeyMods { shift: b("shift"), ctrl: b("ctrl"), alt: b("alt"), meta: false };
    let route = route_key(name, km, |k| tool.captures_keyboard() || tool.claims_key(k));
    match route {
        // `delete_selection`'s YAML on this case's model: a delete that would
        // strand a live reference opens a dialog, which this runner does not
        // hold, so it changes nothing; otherwise one journaled delete.
        KeyRoute::DeleteSelection => {
            let doc = model.document();
            if !doc.selection.is_empty()
                && crate::interpreter::document_views::selection_orphan_count(doc) == 0
            {
                crate::document::op_apply::journal_delete_selection(model, "delete_selection");
            }
        }
        KeyRoute::ToolKey(k) => { tool.on_key_event(model, k, km); }
        KeyRoute::ToolChar(c) => { tool.on_key_event(model, &c, km); }
        KeyRoute::Undo => model.undo(),
        KeyRoute::Redo => model.redo(),
        KeyRoute::SelectTool(id) => {
            tool.deactivate(model);
            *tool = build_gesture_tool(&id);
            tool.activate(model);
        }
        // The level-1 runner holds no system clipboard, so a clipboard chord
        // changes nothing here. No script presses one yet.
        KeyRoute::Clipboard(_) => {}
        // An arrow's `nudge_selection`: the action's two effects on this
        // case's model (`doc.snapshot`, then `doc.translate_selection`'s op).
        // Any other bound caret key is not mirrored here, and says so.
        KeyRoute::Action(cmd) => {
            assert_eq!(cmd.action, "nudge_selection",
                       "key event {ev}: action {:?} is not mirrored at level 1", cmd.action);
            let n = |k: &str| cmd.params.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
            let (dx, dy) = (n("dx"), n("dy"));
            if !model.document().selection.is_empty() && (dx != 0.0 || dy != 0.0) {
                model.begin_txn();
                let _ = crate::document::op_apply::op_apply(
                    model, &serde_json::json!({"op": "move_selection", "dx": dx, "dy": dy}));
                model.commit_txn();
            }
        }
        KeyRoute::Unhandled => {}
        KeyRoute::BadKey => panic!("key event {ev}: {name:?} is not a key the engine takes"),
    }
}

#[cfg(feature = "web")]
/// Gesture case -> canonical document test-JSON (the golden format).
pub fn run_gesture_case_json(tc: &Value, setup_svg: &str) -> String {
    document_to_test_json(run_gesture_case(tc, setup_svg).document())
}

#[cfg(feature = "web")]
/// Run an action case against `setup_svg` CONTENT and return the
/// resulting `AppState`. Dispatches each `actions[i]` through the REAL
/// `dispatch_action` (the same generic dispatcher the UI calls) with
/// the deterministic test id source installed, mirroring the corpus
/// action runner in all four apps. `pub(crate)` because `AppState` is
/// crate-private; external callers use [`run_action_case_json`].
pub(crate) fn run_action_case(
    tc: &Value,
    setup_svg: &str,
) -> crate::workspace::app_state::AppState {
    run_action_case_deferred(tc, setup_svg).0
}

#[cfg(feature = "web")]
/// [`run_action_case`], also returning every effect the run DEFERRED to the
/// UI (what `dispatch_action` returns: `open_dialog` / `close_dialog`), in
/// order. The web performs them after the dispatch; the corpus asserts the
/// dialog they open (`expected_dialog`).
pub(crate) fn run_action_case_deferred(
    tc: &Value,
    setup_svg: &str,
) -> (crate::workspace::app_state::AppState, Vec<Value>) {
    use crate::workspace::app_state::{AppState, TabState};
    let mut deferred: Vec<Value> = Vec::new();

    let doc = svg_to_document(setup_svg);
    let mut st = AppState::new();
    // AppState::new may return empty tabs; guarantee one active tab.
    if st.tabs.is_empty() {
        st.tabs.push(TabState::new());
        st.active_tab = 0;
    }
    // Seed the setup document through the front-door Model constructor
    // (identity view). The tab is rebuilt whole so replay never
    // inherits state from a previous document (the test runner's
    // `set_document_for_test` is `#[cfg(test)]`-only by design).
    st.tabs[st.active_tab] = TabState::with_model(Model::new(doc, None));
    // It is in front, so it holds the paint in hand, as any in the app does.
    st.show_tab(st.active_tab);
    // Optional non-identity view seed (VIEWSEED) — must precede the
    // dispatch loop, since a view action reads the live zoom/pan.
    seed_case_view(&mut st.tabs[st.active_tab].model, tc);

    // `panel_state`: a panel's own fields as an edit before the case left them,
    // written to the panel alone (no default, no selection). A panel this app
    // keeps elsewhere is refused by name: a seed dropped in silence is a case
    // that starts from a plain panel and passes against nothing.
    for (panel, fields) in tc.get("panel_state").and_then(|v| v.as_object()).into_iter().flatten() {
        let id = crate::panels::panel_menu::panel_content_id(panel);
        for (key, value) in fields.as_object().into_iter().flatten() {
            match (id.as_str(), key.as_str()) {
                ("stroke_panel_content", _) => st.stroke_panel.set_field(key, value),
                ("layers_panel_content", "search_query") =>
                    st.layers_search_query = value.as_str().expect("a search text").to_string(),
                ("layers_panel_content", "type_filter") =>
                    st.layers_type_filter = value.as_array().expect("a list of types").iter()
                        .map(|t| t.as_str().expect("a type").to_string()).collect(),
                _ => panic!("Action case {}: panel_state cannot seed {panel}.{key} here", tc["name"]),
            }
        }
    }

    // Install a deterministic id source so creation verbs (new_artboard,
    // new_symbol, …) mint a FIXED id ("01234567" for the first 8 draws),
    // byte-identical across all four apps. A simple per-char counter avoids
    // any cross-language LCG-arithmetic mismatch; cleared after the run.
    {
        use crate::document::artboard::set_test_id_rng;
        let mut counter: u32 = 0;
        set_test_id_rng(Some(Box::new(move || {
            let v = counter;
            counter = counter.wrapping_add(1);
            v
        })));
    }

    // Seed a canvas selection if the case declares one (a list of element
    // paths, e.g. [[0,0],[0,1]]). Selection-dependent verbs (compound shape,
    // align, boolean) consume document.selection, which `select_all` cannot
    // set through the shared dispatch (it is a native intercept). Mirrors
    // run_action_model in the other three apps.
    if let Some(sel) = tc.get("selection").and_then(|v| v.as_array()) {
        use crate::document::controller::Controller;
        use crate::document::document::ElementSelection;
        let entries: Vec<ElementSelection> = sel
            .iter()
            .filter_map(|p| p.as_array())
            .map(|p| {
                ElementSelection::all(
                    p.iter()
                        .filter_map(|n| n.as_u64().map(|u| u as usize))
                        .collect(),
                )
            })
            .collect();
        Controller::set_selection(&mut st.tabs[st.active_tab].model, entries);
    }
    // Optional Layers-panel selection (rows the artist picked in the panel,
    // which no verb sets: the native row click does). The verbs that read
    // `panel.layers_panel_selection` -- delete / duplicate layer selection,
    // new_group -- consume it. Mirrors run_action_model in Swift (2026-10-11).
    if let Some(rows) = tc.get("layers_panel_selection").and_then(|v| v.as_array()) {
        let paths: Vec<Vec<usize>> = rows
            .iter()
            .filter_map(|p| p.as_array())
            .map(|p| p.iter().filter_map(|n| n.as_u64().map(|u| u as usize)).collect())
            .collect();
        if let Some(sel) = st.layers_panel_selection_mut() {
            *sel = paths;
        }
    }

    // Optional pane/dock layout seed: the window verbs (toggle_pane, ...)
    // act on `workspace_layout`, which `AppState::new` builds with no pane
    // layout. The corpus names a golden (`setup_layout`) and the harness
    // resolves it to its test-JSON here (`setup_layout_json`).
    if let Some(l) = tc.get("setup_layout_json").and_then(|v| v.as_str()) {
        st.workspace_layout = crate::workspace::test_json::test_json_to_workspace(l);
    }

    // A case whose actions the app dispatches FROM a panel names it
    // (`panel`, row 435), so that panel's scope fills `panel.*` keys the
    // app-level scope lacks (via `merge_panel_scope`), as a live panel's own
    // click dispatch does (`renderer::run_click_behaviors`). Without the field
    // the dispatch stays app-level.
    let panel_id = tc
        .get("panel")
        .and_then(|v| v.as_str())
        .map(crate::panels::panel_menu::panel_content_id);

    for step in tc["actions"].as_array().unwrap() {
        let action = step["action"].as_str().unwrap();
        // Params are an object of resolved literals (mirrors the
        // production-route transform tests). Default to empty.
        let params: serde_json::Map<String, Value> = step
            .get("params")
            .and_then(|p| p.as_object())
            .cloned()
            .unwrap_or_default();
        let panel_scope = panel_id.as_deref().and_then(|pid| {
            crate::workspace::dock_panel::panel_body_eval_ctx_for(&st, pid)
                .and_then(|ctx| ctx.get("panel").cloned())
        });
        deferred.extend(crate::interpreter::renderer::dispatch_action_in(
            action,
            &params,
            panel_scope.as_ref(),
            &mut st,
        ));
    }
    crate::document::artboard::set_test_id_rng(None);
    (st, deferred)
}

#[cfg(feature = "web")]
/// Action case -> canonical document test-JSON (the golden format).
pub fn run_action_case_json(tc: &Value, setup_svg: &str) -> String {
    let st = run_action_case(tc, setup_svg);
    document_to_test_json(st.tabs[st.active_tab].model.document())
}

/// Run a journal (operations txns-form) case against `setup_svg`
/// CONTENT: each transaction commits explicitly through the production
/// begin/name/commit bracket with every op dispatched via the
/// production `op_apply` — the operations-corpus txns path. (The legacy
/// flat-`ops` form and `history` directives stay in the corpus driver;
/// recordings always emit the txns-form.)
pub fn run_journal_case(tc: &Value, setup_svg: &str) -> Model {
    let doc = svg_to_document(setup_svg);
    let mut model = Model::new(doc, None);
    if let Some(txns) = tc.get("txns").and_then(|v| v.as_array()) {
        for txn in txns {
            model.begin_txn();
            if let Some(name) = txn.get("name").and_then(|v| v.as_str()) {
                model.name_txn(name);
            }
            for op in txn["ops"].as_array().unwrap() {
                let _ = crate::document::op_apply::op_apply(&mut model, op);
            }
            model.commit_txn();
        }
    }
    model
}

/// Journal case -> canonical document test-JSON (the golden format).
pub fn run_journal_case_json(tc: &Value, setup_svg: &str) -> String {
    document_to_test_json(run_journal_case(tc, setup_svg).document())
}

/// Canonical JSON serializer for the key corpus: object keys are
/// emitted in sorted order, arrays in document order, scalars via
/// serde_json (correct string escaping / number formatting). This is
/// the shared cross-language canonicalization — every app must
/// produce byte-identical output for the same resolved commands.
#[allow(dead_code)] // consumed by the #[cfg(test)] corpus runner and the corpus_replay bin, not the app bin
pub fn canon_value(v: &Value) -> String {
    match v {
        Value::Object(m) => {
            let mut ks: Vec<&String> = m.keys().collect();
            ks.sort();
            let body: Vec<String> = ks
                .iter()
                .map(|k| {
                    format!("{}:{}", serde_json::to_string(k).unwrap(), canon_value(&m[*k]))
                })
                .collect();
            format!("{{{}}}", body.join(","))
        }
        Value::Array(a) => {
            let body: Vec<String> = a.iter().map(canon_value).collect();
            format!("[{}]", body.join(","))
        }
        other => serde_json::to_string(other).unwrap(),
    }
}

/// Wrap a resolved command (or its absence) as the canonical result
/// value: `null` when unmapped, else `{action, params}`.
#[allow(dead_code)] // reached only via run_key_group_json (test runner / corpus_replay bin)
fn key_result_value(cmd: &Option<crate::workspace::resolve_key::ResolvedCommand>) -> Value {
    match cmd {
        None => Value::Null,
        Some(c) => {
            let mut o = serde_json::Map::new();
            o.insert("action".into(), Value::String(c.action.clone()));
            o.insert("params".into(), Value::Object(c.params.clone()));
            Value::Object(o)
        }
    }
}

/// Resolve every chord in a key fixture group against the once-loaded
/// bundle `shortcuts` table and return the canonical result array —
/// the key-corpus runner and the golden format in one.
#[allow(dead_code)] // consumed by the #[cfg(test)] corpus runner and the corpus_replay bin, not the app bin
pub fn run_key_group_json(group: &Value) -> String {
    use crate::workspace::resolve_key::{resolve_key_in, KeyChord};
    let ws = crate::interpreter::workspace::Workspace::load()
        .expect("embedded workspace must parse");
    let shortcuts = ws
        .data()
        .get("shortcuts")
        .and_then(|s| s.as_array())
        .cloned()
        .unwrap_or_default();
    let mut arr: Vec<Value> = Vec::new();
    for case in group["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let ch = &case["chord"];
        let b = |k: &str| ch.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
        let chord = KeyChord::new(
            ch["key"].as_str().unwrap(),
            b("ctrl"),
            b("shift"),
            b("alt"),
            b("meta"),
        );
        let cmd = resolve_key_in(&chord, &shortcuts);
        let mut o = serde_json::Map::new();
        o.insert("name".into(), Value::String(name.to_string()));
        o.insert("result".into(), key_result_value(&cmd));
        arr.push(Value::Object(o));
    }
    canon_value(&Value::Array(arr))
}

#[cfg(feature = "web")]
#[cfg(test)]
mod named_panel_tests {
    use super::run_action_case_deferred;
    use serde_json::json;

    const MINIMAL_SVG: &str =
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"></svg>"#;

    fn open_swatch_library(panel: Option<&str>) -> serde_json::Value {
        let mut tc = json!({
            "name": "named_panel_probe",
            "actions": [
                {
                    "action": "open_swatch_options",
                    "params": { "mode": "create", "color": "#ff0000" }
                }
            ]
        });
        if let Some(p) = panel {
            tc["panel"] = json!(p);
        }
        let (_st, deferred) = run_action_case_deferred(&tc, MINIMAL_SVG);
        let od = deferred
            .iter()
            .rev()
            .find_map(|e| e.get("open_dialog"))
            .expect("open_swatch_options defers open_dialog");
        od["params"]["library"].clone()
    }

    #[test]
    fn named_panel_populates_scope_and_absent_panel_stays_app_scoped() {
        assert_eq!(
            open_swatch_library(Some("swatches_panel_content")),
            json!("web_colors"),
            "Swatches panel scope supplies its selected_library default"
        );
        assert_eq!(
            open_swatch_library(Some("brushes_panel_content")),
            json!("default_brushes"),
            "naming another panel supplies THAT panel's selected_library, not Swatches'"
        );
        assert_eq!(
            open_swatch_library(None),
            serde_json::Value::Null,
            "without a panel field the dispatch stays app-scoped"
        );
    }
}
