//! YAML element tree to Dioxus component renderer.
//!
//! Interprets workspace YAML element specs and builds corresponding
//! Dioxus virtual DOM nodes. Since Dioxus renders to HTML/DOM, this
//! is structurally similar to the Flask HTML renderer.

use super::shared_scope::Scope;
use dioxus::prelude::*;
use serde_json;
use std::rc::Rc;

use super::expr;
use super::expr_types::Value;
use crate::workspace::app_state::AppHandle;
use crate::workspace::workspace::PanelKind;

/// Shared context captured once per panel body render, passed to all
/// child element renderers so they don't need to call use_context
/// (which would violate the rules of hooks inside conditional branches).
///
/// `panel_kind` is set by `render_panel` when a panel element is
/// entered, so widget-level event handlers can dispatch panel-state
/// writes (set_panel_state, number_input/checkbox/text_input commit)
/// to the right per-panel state struct on AppState. `None` for
/// widgets rendered outside any panel (e.g., dialog contents,
/// toolbar).
#[derive(Clone)]
struct RenderCtx {
    app: AppHandle,
    revision: Signal<u64>,
    dialog_ctx: super::dialog_view::DialogCtx,
    timer_ctx: super::timer::TimerCtx,
    panel_kind: Option<PanelKind>,
    /// The panel-menu overlay's signal, so a click whose action asked the
    /// host for a menu (`open_menu`, `AppState::pending_menu`) can open it.
    /// `None` where no overlay is provided (a dialog's own tree).
    panel_menu: Option<crate::panels::panel_menu_state::PanelMenuState>,
}

/// Render a YAML element spec into a Dioxus Element.
///
/// The element spec is a serde_json::Value object with fields like
/// `type`, `id`, `style`, `bind`, `behavior`, `children`, `content`.
/// This is the public entry point — call it from a component context.
/// It captures use_context hooks once and passes them through.
pub fn render_element(
    el: &serde_json::Value,
    ctx: &Scope,
) -> Element {
    // Capture hooks ONCE at the top level — never inside conditionals.
    let rctx = RenderCtx {
        app: use_context::<AppHandle>(),
        revision: use_context::<Signal<u64>>(),
        dialog_ctx: use_context::<super::dialog_view::DialogCtx>(),
        timer_ctx: use_context::<super::timer::TimerCtx>(),
        panel_kind: None,
        panel_menu: try_use_context::<crate::panels::panel_menu_state::PanelMenuState>(),
    };
    render_el(el, ctx, &rctx)
}

/// Memoized YAML element component. Only re-renders when el or ctx change.
/// Use this for elements that appear in frequently-rerendering parents
/// (like toolbar elements inside the App component).
#[component]
pub fn MemoYamlElement(el: serde_json::Value, ctx: Scope) -> Element {
    render_element(&el, &ctx)
}

/// Whether the web renders this node by expanding its `foreach` + `do`.
///
/// NOT a `tree_view`: the web's Layers tree is `render_tree_view`, which
/// builds its rows from the live document and carries the tree's own law
/// (the canvas-selection reveal, the keyboard rows, row drag-and-drop, the row
/// context menu, double-click isolation). `lp_tree` gained `foreach` + `do` on
/// 10-27 (567b4031) for the PLAN a native shell expands, and this branch then
/// took it first, so none of that ran on the live web panel (STATUS-jas row
/// 117, measured: no row reveal, focus never in the tree).
pub(crate) fn expands_as_foreach(el: &serde_json::Value) -> bool {
    el.get("foreach").is_some()
        && el.get("do").is_some()
        && el.get("type").and_then(|t| t.as_str()) != Some("tree_view")
}

/// Row 302 slice 2 (ruling 1054 condition 1): the DOM id an element carries,
/// and the template it names when it carries none. A templated id resolves
/// only from the row's own loop variable
/// ([`row_id`](crate::interpreter::foreach::row_id), the engine plan's own
/// resolver); any other is withheld (`""`), with its template returned so the
/// caller can name it as data. A static id is carried as is.
fn dom_id(el: &serde_json::Value, ctx: &serde_json::Value) -> (String, Option<String>) {
    let raw = el.get("id").and_then(|v| v.as_str()).unwrap_or("");
    if !raw.contains("{{") {
        return (raw.to_string(), None);
    }
    match crate::interpreter::foreach::row_id(raw, ctx) {
        Some(s) => (s, None),
        None => (String::new(), Some(raw.to_string())),
    }
}

/// Row 316 (309d) step 2: the accessibility attributes a container carries,
/// `(role, aria-label)`. A container whose summary gives a label
/// ([`ax_label`](crate::interpreter::foreach::ax_label): a literal, or a
/// template resolved by the row rule) is a NAMED GROUP, the twin of the
/// Windows hit surface's Group peer and its Name (row 309b). The role travels
/// with the label because ARIA prohibits a name on a generic `div`, and Chrome
/// drops one. A container with no label carries neither, so its DOM is
/// unchanged. A SCROLLING container ([`container_scrolls`]) is not named in
/// any port: on the Mac a label on one hides its whole subtree from the
/// accessibility tree (measured on a slot 11-28), and Windows names neither.
fn container_ax(el: &serde_json::Value, ctx: &serde_json::Value) -> (Option<&'static str>, Option<String>) {
    if container_scrolls(el) {
        return (None, None);
    }
    match crate::interpreter::foreach::ax_label(el, ctx) {
        Some(label) => (Some("group"), Some(label)),
        None => (None, None),
    }
}

/// Row 316 (309d): whether a container's content scrolls, by its declared
/// `style` (`overflow`, `overflow_x` or `overflow_y` of `auto` or `scroll`).
/// Twin of Swift `YamlElementView.containerScrolls`.
fn container_scrolls(el: &serde_json::Value) -> bool {
    let style = el.get("style");
    ["overflow", "overflow_x", "overflow_y"].iter().any(|k| {
        matches!(style.and_then(|s| s.get(*k)).and_then(|v| v.as_str()), Some("auto" | "scroll"))
    })
}

/// Every element renders through here. A TEMPLATED id is settled once, before
/// any renderer reads it (row 302 slice 2): the renderer receives the element
/// with the id the engine's plan would carry, and a withheld id is named on a
/// layout-neutral wrapper (`display:contents`, `data-id-template`), so a
/// driver can still find the element by its template without the DOM
/// carrying one raw string as the id of every row. ⚠️ Condition 3 (withhold a
/// collision a resolved id takes part in) is NOT applied here: no shipped
/// panel or dialog template resolves, and
/// `no_panel_or_dialog_id_template_resolves_yet` (workspace.rs) reds the day
/// one does.
fn render_el(
    el: &serde_json::Value,
    ctx: &Scope,
    rctx: &RenderCtx,
) -> Element {
    if el.get("id").and_then(|v| v.as_str()).is_some_and(|s| s.contains("{{")) {
        let (id, template) = dom_id(el, ctx);
        let mut settled = el.clone();
        settled["id"] = serde_json::Value::String(id);
        let inner = render_el_settled(&settled, ctx, rctx);
        return match template {
            None => inner,
            Some(t) => rsx! { div { style: "display:contents", "data-id-template": "{t}", {inner} } },
        };
    }
    render_el_settled(el, ctx, rctx)
}

/// [`render_el`] after the element's id is settled.
fn render_el_settled(
    el: &serde_json::Value,
    ctx: &Scope,
    rctx: &RenderCtx,
) -> Element {
    // Handle repeat directive: expand template for each item in source
    if expands_as_foreach(el) {
        if let (Some(repeat), Some(template)) = (el.get("foreach"), el.get("do")) {
            return render_repeat(repeat, template, el, ctx, rctx);
        }
    }

    // _template tag available for native widget overrides when needed.
    // Currently using generic rendering for all templates (matches Flask).

    let etype = el.get("type").and_then(|t| t.as_str()).unwrap_or("placeholder");

    match etype {
        "container" | "row" | "col" => render_container(el, ctx, rctx),
        "grid" => render_grid(el, ctx, rctx),
        "text" => render_text(el, ctx, rctx),
        "button" => render_button(el, ctx, rctx),
        "icon_button" => render_icon_button(el, ctx, rctx),
        "icon_button_group" => render_icon_button_group(el, ctx, rctx),
        "reference_point_widget" => render_reference_point_widget(el, ctx, rctx),
        "icon" => render_icon(el, ctx),
        "slider" => render_slider(el, ctx, rctx),
        "number_input" => render_number_input(el, ctx, rctx),
        "text_input" => render_text_input(el, ctx, rctx),
        "length_input" => render_length_input(el, ctx, rctx),
        "select" => render_select(el, ctx, rctx),
        "icon_select" => render_icon_select(el, ctx, rctx),
        "toggle" | "checkbox" => render_toggle(el, ctx, rctx),
        "radio" => render_radio(el, ctx, rctx),
        "radio_group" => render_radio_group(el, ctx, rctx),
        "combo_box" => render_combo_box(el, ctx, rctx),
        "color_swatch" => render_color_swatch(el, ctx, rctx),
        "gradient_tile" => render_gradient_tile(el, ctx, rctx),
        "gradient_slider" => render_gradient_slider(el, ctx, rctx),
        "fill_stroke_widget" => render_fill_stroke_widget(el, ctx, rctx),
        "color_bar" => render_color_bar(el, ctx, rctx),
        "color_gradient" => render_color_gradient(el, ctx, rctx),
        "color_hue_bar" => render_color_hue_bar(el, ctx, rctx),
        "separator" => render_separator(el, ctx),
        "spacer" => render_spacer(el, ctx),
        "disclosure" => render_disclosure(el, ctx, rctx),
        "panel" => render_panel(el, ctx, rctx),
        "tree_view" => render_tree_view(el, ctx, rctx),
        "element_preview" => render_element_preview(el, ctx, rctx),
        "brush_preview" => render_brush_preview(el, ctx, rctx),
        "dropdown" => render_layers_filter_dropdown(el, ctx, rctx),
        "tabs" => render_tabs(el, ctx, rctx),
        _ => render_placeholder(el, ctx, rctx),
    }
}

/// The class of the cell that a LEAF stands in, when it is one of a 12-column
/// row's cells (`col` in a `row`); none for a container, which carries its own
/// class, and none outside a row, where `col` says nothing (row 647: a leaf's
/// `col` was read by nobody, so in the Gradient panel every label stood on a
/// line above its field).
fn leaf_cell_class(parent: &serde_json::Value, child: &serde_json::Value) -> Option<String> {
    let kind = |v: &serde_json::Value| v.get("type").and_then(|t| t.as_str()).unwrap_or("").to_string();
    if kind(parent) != "row" || matches!(kind(child).as_str(), "container" | "row" | "col") {
        return None;
    }
    child.get("col").and_then(|c| c.as_u64()).map(|n| format!("col-{n}"))
}

/// Render children of an element. A leaf in a row's cell stands in the middle
/// of the row's height, as it does on the Mac.
fn render_children(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Vec<Element> {
    let mut elements = Vec::new();
    if let Some(children) = el.get("children").and_then(|c| c.as_array()) {
        for child in children {
            let drawn = render_el(child, ctx, rctx);
            elements.push(match leaf_cell_class(el, child) {
                Some(class) => rsx! { div { class: "{class}", style: "align-self:center;min-width:0;", {drawn} } },
                None => drawn,
            });
        }
    }
    if let Some(content) = el.get("content") {
        if content.is_object() {
            elements.push(render_el(content, ctx, rctx));
        }
    }
    elements
}

/// Expand a repeat directive: evaluate the source, then render the template
/// once per item with the loop variable injected via Scope.
/// One row's scope in the web's own foreach expansion: `base` with `var`
/// bound to `item` (plus `_index: i`) and the row's own variable recorded
/// ([`ROW_AS`](crate::interpreter::foreach::ROW_AS)), as the engine's
/// `row_scopes` records it, so an id template resolves in the same scope in
/// both (row 302 slice 2).
fn repeat_row_ctx(
    base: &serde_json::Map<String, serde_json::Value>,
    var: &str,
    item: &serde_json::Value,
    i: usize,
) -> serde_json::Value {
    let mut item_obj = item.as_object().cloned().unwrap_or_default();
    item_obj.insert("_index".into(), serde_json::json!(i));
    let mut child = base.clone();
    child.insert(var.into(), serde_json::Value::Object(item_obj));
    child.insert(crate::interpreter::foreach::ROW_AS.into(), serde_json::json!(var));
    serde_json::Value::Object(child)
}

fn render_repeat(
    repeat: &serde_json::Value,
    template: &serde_json::Value,
    el: &serde_json::Value,
    ctx: &Scope,
    rctx: &RenderCtx,
) -> Element {
    let source_expr = repeat.get("source").and_then(|s| s.as_str()).unwrap_or("");
    let var_name = repeat.get("as").and_then(|s| s.as_str()).unwrap_or("item");

    let items = eval_to_json(source_expr, ctx);

    let style = build_style(el, ctx);
    let layout = el.get("layout").and_then(|l| l.as_str()).unwrap_or("column");
    let dir_style = match layout {
        "wrap" => format!("display:flex;flex-wrap:wrap;{style}"),
        "row"  => format!("display:flex;flex-direction:row;{style}"),
        _      => format!("display:flex;flex-direction:column;{style}"),
    };

    // Build a lightweight base context for iteration. Heavy keys like
    // "data" (which may contain the full swatch library) are only included
    // if the template actually references them. The loop variable and any
    // outer loop variables are always included.
    let full_map = ctx.as_object().cloned().unwrap_or_default();
    let template_json = serde_json::to_string(template).unwrap_or_default();
    let mut base_map = serde_json::Map::new();
    for (k, v) in &full_map {
        // Always include small keys; skip heavy keys unless the template references them
        let is_heavy = k == "data" || k == "icons";
        if !is_heavy || template_json.contains(k.as_str()) {
            base_map.insert(k.clone(), v.clone());
        }
    }

    let mut children = Vec::new();
    if let Some(arr) = items.as_array() {
        for (i, item) in arr.iter().enumerate() {
            let child_ctx = Scope::from(repeat_row_ctx(&base_map, var_name, item, i));
            children.push(render_el(template, &child_ctx, rctx));
        }
    }

    let id = get_id(el);
    rsx! {
        div {
            id: "{id}",
            style: "{dir_style}",
            for child in children {
                {child}
            }
        }
    }
}

/// Evaluate a path expression and return the result as a serde_json::Value.
/// Walks the JSON context directly, handling bracket notation for dynamic keys.
fn eval_to_json(source: &str, ctx: &serde_json::Value) -> serde_json::Value {
    // Parse and evaluate via the expression evaluator to resolve dynamic
    // paths like data.swatch_libraries[lib.id].swatches
    let result = expr::eval(source, ctx);

    // The expression evaluator returns Value::Str for JSON objects/arrays
    // (serialized). Try to parse it back to serde_json.
    match result {
        Value::Null => serde_json::Value::Null,
        Value::Str(ref s) => {
            // Might be serialized JSON (object or array)
            serde_json::from_str(s).unwrap_or_else(|_| serde_json::Value::String(s.clone()))
        }
        Value::Number(n) => serde_json::json!(n),
        Value::Bool(b) => serde_json::json!(b),
        Value::Color(ref c) => serde_json::Value::String(c.clone()),
        Value::List(ref items) => {
            serde_json::Value::Array(items.clone())
        }
        Value::Path(ref indices) => serde_json::json!({
            "__path__": indices.iter().map(|&i| i as u64).collect::<Vec<_>>()
        }),
        Value::Closure { .. } => serde_json::Value::Null,
    }
}

// ── Generic behavior dispatch ──────────────────────────────────

/// Apply dialog state when a confirm action is dispatched (the native
/// confirms the YAML does not yet express: the paragraph dialogs' OKs).
fn apply_dialog_confirm(
    action: &str,
    dialog: &serde_json::Map<String, serde_json::Value>,
    st: &mut crate::workspace::app_state::AppState,
) {
    match action {
        // swatch_options_confirm: the YAML's `swatch.store` (run by
        // `run_in_swatches_store`) does the write, on every route. Until
        // 2026-10-25 this arm did it natively and the YAML only logged.
        // save_swatch_library_confirm: the YAML's `swatch.save_library`
        // (run by `run_in_swatches_store`) saves, and the dispatch drains the
        // queued write as a download. Until 2026-11-17 this arm saved
        // natively (a download of `<name>.json` only).
        // Phase 8: Justification dialog OK. Commit the 11 dialog
        // fields as jas:* attributes onto every paragraph wrapper
        // tspan in the selection, through `paragraph_host`, the law
        // the engine runs too. A blank field (the paragraphs differ)
        // leaves each wrapper's own value.
        "paragraph_justification_confirm" => {
            st.apply_justification_dialog_to_selection(
                JustificationDialogValues::from_dialog(|k| dialog.get(k).cloned()));
        }
        // Phase 9: Hyphenation dialog OK. Commits the master
        // checkbox + 7 jas:hyphenate-* attributes onto every
        // paragraph wrapper in the selection. The master mirrors
        // panel.hyphenate so the main panel's checkbox stays in
        // sync after the OK fires (panel.hyphenate read live from
        // the wrapper next time the panel renders).
        "paragraph_hyphenation_confirm" => {
            st.apply_hyphenation_dialog_to_selection(
                HyphenationDialogValues::from_dialog(|k| dialog.get(k).cloned()));
        }
        // brush_options_confirm is handled by the
        // brush.options_confirm effect handler in effects.rs (the
        // Phase 7.6 unification), with the open DialogState seeded
        // into the brushes store by run_in_brushes_store.
        _ => {}
    }
}

// The two dialogs' values and their OK law live in the ungated
// `paragraph_host`, which the engine calls too.
pub(crate) use crate::interpreter::paragraph_host::{
    HyphenationDialogValues, JustificationDialogValues,
};

/// Fill `ctx.panel` with the keys of a panel's `scope` that it LACKS. A key the
/// app scope already defines is never overridden, so passing a scope can only
/// turn a null read into a value: an action that resolves today resolves the
/// same way.
fn merge_panel_scope(ctx: &mut serde_json::Value, scope: &serde_json::Value) {
    let (Some(root), Some(scope)) = (ctx.as_object_mut(), scope.as_object()) else { return };
    let panel = root.entry("panel").or_insert_with(|| serde_json::json!({}));
    if let Some(panel) = panel.as_object_mut() {
        for (k, v) in scope {
            panel.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
}

/// Close tab `index` the way the spec says (actions.yaml `close_tab`): an
/// edited document asks to save first (the deferred `open_dialog` of
/// `save_changes_tab`), and an unedited one is removed. `close_tab` reads
/// `active_document`, so the tab is made active first. The tab strip's x and
/// Cmd-W both come here; the caller opens the returned dialog. An index past
/// the last tab does nothing.
pub(crate) fn request_close_tab(st: &mut crate::workspace::app_state::AppState, index: usize) -> Vec<serde_json::Value> {
    if index >= st.tabs.len() {
        return Vec::new();
    }
    st.active_tab = index;
    let mut params = serde_json::Map::new();
    params.insert("index".into(), serde_json::json!(index));
    dispatch_action("close_tab", &params, st)
}

/// Headless counterpart to [`apply_deferred_dialog_effects`], mutating a plain
/// `Option<DialogState>` without a Dioxus `Signal`.
pub(crate) fn apply_deferred_dialog_effects_to(
    effects: &[serde_json::Value],
    st: &crate::workspace::app_state::AppState,
    dialog: &mut Option<super::dialog_state::DialogState>,
) -> bool {
    let mut changed = false;
    for eff in effects {
        if let Some(cd) = eff.get("close_dialog") {
            *dialog = dialog.take().and_then(|ds| {
                super::dialog_view::return_to_parent(ds, cd.get("result").cloned())
            });
            changed = true;
        }
        if let Some(od) = eff.get("open_dialog") {
            let dlg_id = od.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let raw_params = od.get("params").and_then(|p| p.as_object()).cloned().unwrap_or_default();
            let live_state = crate::workspace::dock_panel::build_live_state_map(st);
            let outer_scope = build_dialog_outer_scope(st);
            let result_to = od.get("result_to").and_then(|r| r.as_str());
            let nested = od.get("nested").and_then(|n| n.as_bool()).unwrap_or(false);
            if let Some(mut ds) = super::dialog_state::build_dialog_state(
                dlg_id, &raw_params, &live_state, &outer_scope,
            ) {
                if let Some(open) = dialog.take() {
                    super::dialog_view::nest_over_if(&mut ds, open, result_to, nested);
                }
                *dialog = Some(ds);
            }
            changed = true;
        }
    }
    changed
}

/// Apply the dialog effects a dispatch deferred (`close_dialog`, `open_dialog`
/// with its `result_to`), in order, once the `AppState` borrow is released:
/// opening a dialog reads the app's live state. A click and a tab close both
/// come here.
pub(crate) fn apply_deferred_dialog_effects(
    effects: &[serde_json::Value],
    app: &crate::workspace::app_state::AppHandle,
    dialog_signal: &mut Signal<Option<super::dialog_view::DialogState>>,
) {
    if effects.is_empty() {
        return;
    }
    let mut current = dialog_signal();
    let changed = {
        let st = app.borrow();
        apply_deferred_dialog_effects_to(effects, &st, &mut current)
    };
    if changed {
        dialog_signal.set(current);
    }
}

/// `dispatch_action` with no panel scope: the app scope alone.
/// Commit a Layers-row rename (LYR-073, LYR-091): what the input holds (its
/// draft from `oninput`, or `initial` when nothing was typed) becomes the
/// element's `common.name` (empty clears it) as ONE undo step, and rename mode
/// ends. Only while `path` is still the row being renamed, so a blur after an
/// Enter commits nothing twice. ONE path for every target: the non-wasm build
/// used to read no value and exit without committing.
pub(crate) fn commit_layer_rename(st: &mut crate::workspace::app_state::AppState, path: &[usize], initial: &str) {
    if st.layers_renaming().as_deref() != Some(path) {
        return;
    }
    let val = st
        .panel_view_mut()
        .and_then(|v| v.layers_rename_draft.take())
        .unwrap_or_else(|| initial.to_string());
    if let Some(tab) = st.tab_mut() {
        tab.model.begin_txn();
        let mut doc = tab.model.document().clone();
        if let Some(elem) = doc.get_element_mut(&path.to_vec()) {
            elem.common_mut().name = if val.is_empty() { None } else { Some(val) };
        }
        tab.model.set_document(doc);
        tab.model.commit_txn();
    }
    if let Some(v) = st.panel_view_mut() {
        v.layers_renaming = None;
    }
}

pub(crate) fn dispatch_action(action: &str, params: &serde_json::Map<String, serde_json::Value>, st: &mut crate::workspace::app_state::AppState) -> Vec<serde_json::Value> {
    dispatch_action_in(action, params, None, st)
}

/// Dispatch `action`. An action dispatched FROM a panel passes that panel's
/// scope, which fills the keys the app scope lacks ([`merge_panel_scope`]).
/// Until 2026-09-26 every action evaluated in the app scope alone, so a
/// panel's own keys (`panel.selected_library` for Brushes) read as null.
pub(crate) fn dispatch_action_in(action: &str, params: &serde_json::Map<String, serde_json::Value>, panel_scope: Option<&serde_json::Value>, st: &mut crate::workspace::app_state::AppState) -> Vec<serde_json::Value> {
    dispatch_action_in_dialog(action, params, panel_scope, None, st)
}

/// As [`dispatch_action_in`], also threading the open dialog stack so actions
/// fired from a dialog can read `dialog.*`, pop/push dialogs mid-batch (e.g.
/// `apply_brush_changes_to_strokes`), and seed `brush.options_confirm` with
/// the active dialog.
fn dispatch_action_in_dialog(
    action: &str,
    params: &serde_json::Map<String, serde_json::Value>,
    panel_scope: Option<&serde_json::Value>,
    active_dialog: Option<&mut Option<super::dialog_state::DialogState>>,
    st: &mut crate::workspace::app_state::AppState,
) -> Vec<serde_json::Value> {
    let deferred = dispatch_action_in_body(action, params, panel_scope, active_dialog, st);
    // The host half of Save Brush Library on the web: every queued library
    // write leaves as a browser download, once, after the action that queued
    // it (the brush-library design, B.3). Off wasm the queue stays on
    // `AppState` for the caller to read.
    #[cfg(target_arch = "wasm32")]
    drain_pending_writes(st, crate::workspace::clipboard::download_file);
    deferred
}

/// Hand every queued host write (`AppState::pending_writes`, filled by
/// `brush.save_library`, `swatch.save_library`) to `sink` as `(file name,
/// pretty JSON)`, oldest first, and empty the queue. A brush library goes out
/// as `<slug>.json`, its manifest; installing it is placing that file at
/// `workspace/brushes/<slug>/library.json`. A swatch library goes out as
/// `<id>.json`, the shape of `workspace/swatches/<id>.json`, and a gradient
/// library likewise (`workspace/gradients/<id>.json`). A write of any other kind is
/// dropped, as no host here knows where it goes.
pub(crate) fn drain_pending_writes(
    st: &mut crate::workspace::app_state::AppState,
    mut sink: impl FnMut(&str, &str),
) {
    for w in std::mem::take(&mut st.pending_writes) {
        let slug = w.get("slug").and_then(|v| v.as_str()).unwrap_or("");
        let kind = w.get("kind").and_then(|v| v.as_str());
        if matches!(kind, Some("brush_library" | "swatch_library" | "gradient_library")) && !slug.is_empty() {
            let body = serde_json::to_string_pretty(&w["manifest"]).unwrap_or_default();
            sink(&format!("{slug}.json"), &body);
        }
    }
}

fn dispatch_action_in_body(
    action: &str,
    params: &serde_json::Map<String, serde_json::Value>,
    panel_scope: Option<&serde_json::Value>,
    active_dialog: Option<&mut Option<super::dialog_state::DialogState>>,
    st: &mut crate::workspace::app_state::AppState,
) -> Vec<serde_json::Value> {
    // Recorder seam hook (Arc 1 S2, dormant unless armed): records
    // depth-0 dispatches on the action seam / segments an open gesture
    // case. RAII so every early return below unwinds the depth.
    let _recorder_guard = crate::recorder::hooks::ActionGuard::enter(action, params, st);

    // Native intercept: the Window-menu panel toggle (actions.yaml
    // `toggle_panel`), which runs the action's one effect, the shared
    // `toggle_panel` layout op. An unknown/garbage panel id resolves to
    // Layers via parse_panel_kind and never panics. A reopened Color panel
    // keeps its mode (COLOR.md §Color modes), as Swift's does.
    if action == "toggle_panel" {
        if let Some(panel_id) = params.get("panel").and_then(|v| v.as_str()) {
            let kind = crate::workspace::layout_apply::parse_panel_kind(panel_id);
            crate::workspace::layout_apply::layout_apply(
                &mut st.workspace_layout,
                &crate::workspace::layout_apply::op_toggle_panel(kind),
            );
            // Row 111 (actions.yaml toggle_panel): a panel the act left on
            // screen is brought into the dock's visible area after the render.
            if let Some(tab) = toggle_panel_view_target(&st.workspace_layout, kind) {
                schedule_scroll_into_view(tab);
            }
        }
        return Vec::new();
    }

    // Native intercept: `remove_tab` (actions.yaml) closes a tab WITHOUT
    // prompting. Its YAML removes a canvas element and renumbers a tab count,
    // which describe the tab bar this app keeps natively in `AppState::tabs`,
    // so the intercept is that model's own close. Save Changes' Discard
    // reaches it through `discard_and_close_tab` (design 2026-10-14 §10).
    if action == "remove_tab" {
        if let Some(index) = params.get("index").and_then(|v| v.as_u64()) {
            st.close_tab(index as usize);
        }
        return Vec::new();
    }

    // Native intercept: artboards_panel_select with shift/meta modifier.
    // The YAML action's else-branch is a no-op stub; native apps handle
    // range-extend (shift) and toggle (meta) directly. ARTBOARDS.md
    // §Panel Selection.
    if action == "artboards_panel_select" {
        let modifier = params.get("modifier").and_then(|v| v.as_str()).unwrap_or("none");
        if modifier == "shift" || modifier == "meta" {
            if let Some(target_id) = params.get("artboard_id").and_then(|v| v.as_str()) {
                apply_artboards_panel_select_modifier(st, target_id, modifier);
            }
            return Vec::new();
        }
    }

    // Native intercept: reference-aware Layers-panel delete (warn-then-orphan).
    // `delete_layer_selection` asks in its own YAML since row 327 (through
    // `active_document.layers_panel_selection_orphan_count`, which
    // `document_views` builds from `st.layers_panel_selection`), so the
    // native intercept that stood here is retired and the action runs like
    // any other; the engine (the Windows shell's route) now asks too.

    // Native intercept: track the Concepts-panel selection (CONCEPTS.md §6).
    // `concepts_panel_select` is BOTH a generic `set_panel_state` (which drives
    // the panel UI binding via the YAML catalog) AND the source of the native
    // `st.concepts_selected` that `place_concept_instance` reads. So set the
    // native field here and DO NOT return — fall through so the YAML effect
    // still runs (the "native in addition to set_panel_state" contract).
    if action == "concepts_panel_select" {
        st.concepts_selected = params
            .get("concept_id")
            .and_then(|v| v.as_str())
            .map(String::from);
    }

    // Phase 4: open_layer_options is now pure YAML. It resolves the
    // target layer via element_at(path_from_id(param.layer_id)) and
    // packs its current state as open_dialog params.
    // Fall through to YAML actions catalog
    let ws = crate::interpreter::workspace::Workspace::load();
    if let Some(ws) = ws {
        if let Some(action_def) = ws.actions().get(action) {
            if let Some(serde_json::Value::Array(effects)) = action_def.get("effects") {
                // Merge action-declared param defaults into the
                // caller's params before building the eval ctx, so
                // effects that reference `param.anchor_x` (etc.)
                // resolve to the action spec's default rather than
                // Null when the caller omits the param. Without this,
                // `dispatch_action("zoom_in", &empty, ...)` -- the
                // path that fires from Cmd+= and from the menu --
                // sees param.anchor_x == Null in doc.zoom.apply, and
                // the -1 sentinel for "anchor at viewport center"
                // never fires; the action anchors at (0, 0) instead
                // (visible to the user as the upper-left corner).
                let mut merged: serde_json::Map<String, serde_json::Value>
                    = params.clone();
                if let Some(serde_json::Value::Object(action_params))
                    = action_def.get("params")
                {
                    for (name, spec) in action_params {
                        if merged.contains_key(name) { continue; }
                        let default = match spec {
                            serde_json::Value::Object(o) => o.get("default").cloned(),
                            other => Some(other.clone()),
                        };
                        if let Some(default) = default {
                            merged.insert(name.clone(), default);
                        }
                    }
                }
                let mut eval_ctx = build_appstate_ctx(&merged, st);
                if let Some(scope) = panel_scope {
                    merge_panel_scope(&mut eval_ctx, scope);
                }
                if let Some(Some(ds)) = active_dialog.as_deref() {
                    sync_dialog_into_ctx(&mut eval_ctx, Some(ds), st);
                }
                // OP_LOG.md §9: name the transaction with the dispatched action
                // verb so every menu/keyboard/panel-driven undoable txn is
                // legible (closes the name=None hole on the primary action
                // surface). `action` is already in scope here.
                return run_yaml_effects_named_in_dialog(
                    effects, &eval_ctx, st, Some(action), active_dialog,
                );
            }
        }
    }
    vec![]
}

/// Resolve a `dispatch` effect's params map. String values are
/// expression strings: evaluated against ctx, with the bare-identifier
/// fallback (`{ target: artboard }` resolves to the literal string
/// `"artboard"` rather than null). Mirrors the behavior in
/// `build_mouse_event_handler`.
fn resolve_dispatch_params(
    raw: &serde_json::Map<String, serde_json::Value>,
    ctx: &serde_json::Value,
) -> serde_json::Map<String, serde_json::Value> {
    let mut resolved = serde_json::Map::new();
    for (k, v) in raw {
        let val = if let Some(expr_str) = v.as_str() {
            // A bare identifier that evaluates to null is its own name
            // (`{ target: artboard }` is the string "artboard"). The rule is
            // the effects runner's, shared so the two dispatches cannot drift.
            super::effects::dispatch_param_value(expr_str, &super::expr::eval(expr_str, ctx))
        } else {
            v.clone()
        };
        resolved.insert(k.clone(), val);
    }
    resolved
}

/// Apply `set: { key: value, ... }` effects to AppState (schema-driven).
///
/// Validates each key against the schema, coerces the value, and dispatches
/// to the appropriate AppState setter. Writes are applied as a batch — all
/// coercions run before any writes are committed.
fn apply_set_effects(
    set_map: &serde_json::Map<String, serde_json::Value>,
    st: &mut crate::workspace::app_state::AppState,
) {
    use super::schema::{set_key_home, SetKeyHome, coerce_value, Diagnostic};

    let mut pending: Vec<(String, serde_json::Value)> = Vec::new();
    let mut declared: Vec<(String, serde_json::Value)> = Vec::new();
    let mut diagnostics: Vec<Diagnostic> = Vec::new();

    for (key, val) in set_map {
        match set_key_home(key.as_str()) {
            SetKeyHome::Unknown => {
                diagnostics.push(Diagnostic::warning(key, "unknown_key"));
            }
            SetKeyHome::Declared(entry) => {
                match coerce_value(val, &entry) {
                    Err(reason) => {
                        diagnostics.push(Diagnostic::error(key, reason));
                    }
                    Ok(coerced) => {
                        declared.push((key.clone(), coerced));
                    }
                }
            }
            SetKeyHome::Typed(entry) => {
                if !entry.writable {
                    diagnostics.push(Diagnostic::warning(key, "field_not_writable"));
                    continue;
                }
                match coerce_value(val, &entry) {
                    Err(reason) => {
                        diagnostics.push(Diagnostic::error(key, reason));
                    }
                    Ok(coerced) => {
                        pending.push((key.clone(), coerced));
                    }
                }
            }
        }
    }

    // Log diagnostics (use web_sys::console::warn_1 in web context, else eprintln)
    for d in &diagnostics {
        #[cfg(target_arch = "wasm32")]
        {
            let msg = format!("[set:] {} key={:?} reason={}", d.level, d.key, d.reason);
            web_sys::console::warn_1(&msg.into());
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            eprintln!("[set:] {} key={:?} reason={}", d.level, d.key, d.reason);
        }
    }

    // Apply all successful writes as a batch. A gradient key edits the
    // gradient the panel shows, which is the selection's (the dock lays
    // `gradient_host::live_values` over the panel), so the panel struct is
    // read from the selection first; otherwise the apply below writes the
    // struct's last values over every field the key did not name.
    if pending.iter().any(|(key, _)| key.starts_with("gradient_")) {
        st.sync_gradient_panel_from_selection();
    }
    let gradient_keys: Vec<String> = pending.iter()
        .filter(|(key, _)| key.starts_with("gradient_")).map(|(key, _)| key.clone()).collect();
    for (key, val) in pending {
        set_app_state_field(key.as_str(), &val, st);
    }
    // A declared key with no typed slot is the active document's.
    if let Some(tab) = st.tab_mut() {
        for (key, val) in declared {
            tab.state.insert(key, val);
        }
    }
    // Each gradient_* key written reaches the selection by its own law
    // (`AppState::apply_gradient_panel_keys`).
    if !gradient_keys.is_empty() {
        st.apply_gradient_panel_keys(&gradient_keys.iter().map(String::as_str).collect::<Vec<_>>());
    }
}

/// Apply a `select: { target, list, scope, scope_value, mode }` effect
/// to the active panel's state. Used by tile-style panels (swatches,
/// brushes) for click-to-select semantics with optional shift / ctrl
/// modifiers.
///
/// - `target`: expression for the list-item value to add (e.g. an
///   index, a slug).
/// - `list`: panel-state field name holding the selection list.
/// - `scope`: panel-state field name holding the scope identifier
///   (e.g. selected_library). Cleared and reset to `scope_value` if
///   the click is in a different scope.
/// - `scope_value`: expression for the new scope value.
/// - `mode`: "auto" (default), "single", "toggle", "extend". `auto`
///   reads `event.shift` / `event.ctrl` / `event.meta` to choose
///   between single, toggle, and extend.
fn apply_select_effect(
    spec: &serde_json::Map<String, serde_json::Value>,
    eval_ctx: &serde_json::Value,
    st: &mut crate::workspace::app_state::AppState,
) {
    let target_expr = spec.get("target").and_then(|v| v.as_str()).unwrap_or("");
    let list_field = spec.get("list").and_then(|v| v.as_str()).unwrap_or("");
    let scope_field = spec.get("scope").and_then(|v| v.as_str()).unwrap_or("");
    let scope_value_expr = spec.get("scope_value").and_then(|v| v.as_str()).unwrap_or("");
    let mode = spec.get("mode").and_then(|v| v.as_str()).unwrap_or("auto");
    if list_field.is_empty() {
        return;
    }
    let target = super::effects::value_to_json(&super::expr::eval(target_expr, eval_ctx));
    let scope_value = if scope_value_expr.is_empty() {
        serde_json::Value::Null
    } else {
        super::effects::value_to_json(&super::expr::eval(scope_value_expr, eval_ctx))
    };

    // Read modifier state from the event ctx if mode is auto.
    let event = eval_ctx.get("event");
    let shift = event.and_then(|e| e.get("shift")).and_then(|v| v.as_bool()).unwrap_or(false);
    let ctrl_or_meta = event.and_then(|e| e.get("ctrl")).and_then(|v| v.as_bool()).unwrap_or(false)
        || event.and_then(|e| e.get("meta")).and_then(|v| v.as_bool()).unwrap_or(false);
    let effective_mode = match mode {
        "auto" => {
            if shift { "extend" }
            else if ctrl_or_meta { "toggle" }
            else { "single" }
        }
        m => m,
    };

    // Currently the only typed panel that uses select: is Swatches.
    // When other panels adopt it, add their typed-state branches
    // here (or generalize via a panel-state trait).
    let target_idx = target.as_i64();
    if list_field == "selected_swatches" {
        let sp = &mut st.swatches_panel;
        // Scope check.
        if !scope_field.is_empty() {
            let new_scope = scope_value.as_str().unwrap_or("").to_string();
            if !new_scope.is_empty() && new_scope != sp.selected_library {
                sp.selected_library = new_scope;
                if let Some(idx) = target_idx {
                    sp.selected_swatches = vec![idx];
                }
                return;
            }
        }
        let Some(idx) = target_idx else { return };
        let cur = &sp.selected_swatches;
        let new_list = match effective_mode {
            "toggle" => {
                if cur.contains(&idx) {
                    cur.iter().copied().filter(|v| v != &idx).collect()
                } else {
                    let mut l = cur.clone();
                    l.push(idx);
                    l
                }
            }
            "extend" => {
                if let Some(&anchor) = cur.first() {
                    let (lo, hi) = if anchor <= idx { (anchor, idx) } else { (idx, anchor) };
                    (lo..=hi).collect()
                } else {
                    vec![idx]
                }
            }
            _ => vec![idx],
        };
        sp.selected_swatches = new_list;
    }
}

/// Write a single validated+coerced value to the appropriate AppState field.
fn set_app_state_field(
    key: &str,
    val: &serde_json::Value,
    st: &mut crate::workspace::app_state::AppState,
) {
    use crate::geometry::element::Color;
    use crate::workspace::app_state::{recolor_fill, recolor_stroke};

    match key {
        "fill_on_top" => {
            if let Some(b) = val.as_bool() { st.fill_on_top = b; }
        }
        "active_tool" => {
            if let Some(kind) = val.as_str().and_then(parse_tool_kind) {
                if st.active_tool != kind {
                    // Route through the tool lifecycle rather than a bare
                    // field write: deactivate the previous tool (on_leave)
                    // and activate the new one (init_tool resets its state
                    // defaults, then on_enter). A bare `st.active_tool = kind`
                    // left newly-selectable YAML tools un-activated, so their
                    // tool-local state was never initialized — the source of
                    // the inconsistent state read on first repaint.
                    st.set_tool(kind);
                    if let Some(tab) = st.tab_mut() {
                        if let Some(tool) = tab.tools.get_mut(&kind) {
                            tool.activate(&mut tab.model);
                        }
                    }
                }
            }
        }
        // The YAML colour route (swatch / hex / colour-bar click through
        // set_active_color). Colour-ONLY, exactly like
        // AppState::set_active_color: a null clears the paint, a hex
        // recolours it and preserves every other attribute — the element's
        // fill opacity, or its stroke width / cap / join / dash /
        // arrowheads (STROKEWIDTH, 2026-07-24).
        "fill_color" => {
            let color = if val.is_null() { None } else { val.as_str().and_then(Color::from_hex) };
            match color {
                None if val.is_null() => {
                    if st.apply_fill_to_edit_session(None, false) {
                        return;
                    }
                    st.app_default_fill = None;
                    if let Some(tab) = st.tabs.get_mut(st.active_tab) {
                        tab.model.default_fill = None;
                        if !tab.model.document().selection.is_empty() {
                            tab.model.with_txn(|m| {
                                crate::document::controller::Controller::set_selection_fill(m, None);
                            });
                        }
                    }
                }
                // Unparseable hex: leave everything alone.
                None => {}
                Some(color) => {
                    if st.apply_fill_to_edit_session(Some(color), false) {
                        return;
                    }
                    st.app_default_fill = Some(recolor_fill(st.app_default_fill, color));
                    if let Some(tab) = st.tabs.get_mut(st.active_tab) {
                        tab.model.default_fill = Some(recolor_fill(tab.model.default_fill, color));
                        if !tab.model.document().selection.is_empty() {
                            tab.model.with_txn(|m| {
                                crate::document::controller::Controller::map_selection_fill(
                                    m, |f| Some(recolor_fill(f, color)));
                            });
                        }
                    }
                }
            }
        }
        "stroke_color" => {
            if val.is_null() {
                st.app_default_stroke = None;
                if let Some(tab) = st.tabs.get_mut(st.active_tab) {
                    tab.model.default_stroke = None;
                    if !tab.model.document().selection.is_empty() {
                        tab.model.with_txn(|m| {
                            crate::document::controller::Controller::set_selection_stroke(m, None);
                        });
                    }
                }
            } else if let Some(color) = val.as_str().and_then(Color::from_hex) {
                st.app_default_stroke = Some(recolor_stroke(st.app_default_stroke, color));
                if let Some(tab) = st.tabs.get_mut(st.active_tab) {
                    tab.model.default_stroke = Some(recolor_stroke(tab.model.default_stroke, color));
                    if !tab.model.document().selection.is_empty() {
                        tab.model.with_txn(|m| {
                            crate::document::controller::Controller::map_selection_stroke(
                                m, |s| Some(recolor_stroke(s, color)));
                        });
                    }
                }
            }
        }
        "stroke_width" => {
            if let Some(w) = val.as_f64() {
                // The weight input's panel field, same as every other
                // `stroke_*` key below writes its own — the flat global and
                // the panel field are ONE slot in this port, and the apply
                // reads the width from `stroke_panel.weight`. Without this
                // an out-of-panel `set: { stroke_width }` (actions.yaml
                // `reset_fill_stroke`) moved the defaults but left the
                // panel's committed weight stale.
                st.stroke_panel.weight = w;
                if let Some(ref mut s) = st.app_default_stroke {
                    s.width = w;
                }
                if let Some(tab) = st.tabs.get_mut(st.active_tab) {
                    if let Some(ref mut s) = tab.model.default_stroke {
                        s.width = w;
                    }
                }
            }
        }
        // Stroke panel fields
        "stroke_cap" => { if let Some(s) = val.as_str() { st.stroke_panel.cap = s.into(); } }
        "stroke_join" => { if let Some(s) = val.as_str() { st.stroke_panel.join = s.into(); } }
        "stroke_miter_limit" => { if let Some(n) = val.as_f64() { st.stroke_panel.miter_limit = n; } }
        "stroke_align" => { if let Some(s) = val.as_str() { st.stroke_panel.align = s.into(); } }
        "stroke_dashed" => { if let Some(b) = val.as_bool() { st.stroke_panel.dashed = b; } }
        "stroke_dash_1" => { if let Some(n) = val.as_f64() { st.stroke_panel.dash_1 = n; } }
        "stroke_gap_1" => { if let Some(n) = val.as_f64() { st.stroke_panel.gap_1 = n; } }
        "stroke_dash_2" => { st.stroke_panel.dash_2 = val.as_f64(); }
        "stroke_gap_2" => { st.stroke_panel.gap_2 = val.as_f64(); }
        "stroke_dash_3" => { st.stroke_panel.dash_3 = val.as_f64(); }
        "stroke_gap_3" => { st.stroke_panel.gap_3 = val.as_f64(); }
        "stroke_start_arrowhead" => { if let Some(s) = val.as_str() { st.stroke_panel.start_arrowhead = s.into(); } }
        "stroke_end_arrowhead" => { if let Some(s) = val.as_str() { st.stroke_panel.end_arrowhead = s.into(); } }
        "stroke_start_arrowhead_scale" => { if let Some(n) = val.as_f64() { st.stroke_panel.start_arrowhead_scale = n; } }
        "stroke_end_arrowhead_scale" => { if let Some(n) = val.as_f64() { st.stroke_panel.end_arrowhead_scale = n; } }
        "stroke_link_arrowhead_scale" => { if let Some(b) = val.as_bool() { st.stroke_panel.link_arrowhead_scale = b; } }
        "stroke_arrow_align" => { if let Some(s) = val.as_str() { st.stroke_panel.arrow_align = s.into(); } }
        "stroke_profile" => { if let Some(s) = val.as_str() { st.stroke_panel.profile = s.into(); } }
        "stroke_profile_flipped" => { if let Some(b) = val.as_bool() { st.stroke_panel.profile_flipped = b; } }
        // Gradient panel fields (Phase 5 follow-up). Each write
        // also triggers apply_gradient_panel_keys below.
        "gradient_type" => { if let Some(s) = val.as_str() { st.gradient_panel.gtype = s.into(); } }
        "gradient_angle" => { if let Some(n) = val.as_f64() { st.gradient_panel.angle = n; } }
        "gradient_aspect_ratio" => { if let Some(n) = val.as_f64() { st.gradient_panel.aspect_ratio = n; } }
        "gradient_method" => { if let Some(s) = val.as_str() { st.gradient_panel.method = s.into(); } }
        "gradient_dither" => { if let Some(b) = val.as_bool() { st.gradient_panel.dither = b; } }
        "gradient_stroke_sub_mode" => { if let Some(s) = val.as_str() { st.gradient_panel.stroke_sub_mode = s.into(); } }
        // A library's tile: the panel shows the whole gradient, and the selection
        // then takes it.
        "gradient_value" => {
            if let Some(g) = crate::interpreter::gradient_host::gradient_from_library(val) {
                st.gradient_panel.show(&g);
                st.gradient_panel.value = val.clone();
            }
        }
        // The slider's finished gesture (WIDGET_EVENTS.md §The stops kind):
        // the whole list, which the selection then takes.
        "gradient_stops" => {
            if let Some(stops) = crate::interpreter::gradient_host::stops_from_json(val)
                .filter(|s| s.len() >= 2) {
                st.gradient_panel.stops = stops;
            }
        }
        // A stop combo: the panel's stops take the stop-edit law at the
        // selected index, which follows the stop (gradient_host::edit_stop).
        "gradient_stop_opacity" | "gradient_stop_location" | "gradient_stop_delete"
        | "gradient_stop_color" => {
            let field = crate::interpreter::gradient_host::stop_field(key).unwrap_or_default();
            let gp = &mut st.gradient_panel;
            if let Some((stops, moved)) = crate::interpreter::gradient_host::stop_key_edit(
                &gp.stops, gp.selected_stop_index, field, val) {
                gp.stops = stops;
                gp.selected_stop_index = moved as i64;
            }
        }
        // The eyedropper button arms a one-shot pick (row 198, step 4);
        // `AppState::try_pick_gradient_stop` answers the next canvas press.
        "gradient_stop_picking" => {
            st.gradient_panel.picking = val.as_bool().unwrap_or(false);
        }
        // The Location combo on a midpoint: the selected pair takes the
        // absolute location by the slider law (gradient_host::drag_midpoint).
        "gradient_midpoint_location" => {
            let gp = &mut st.gradient_panel;
            if let Some(stops) = crate::interpreter::gradient_host::drag_midpoint(
                &gp.stops, gp.selected_midpoint_index, val) {
                gp.stops = stops;
            }
        }
        // Align panel fields — mirrors of AlignPanelState per
        // ALIGN.md Panel state.
        "align_to" => {
            if let Some(s) = val.as_str() {
                if let Some(mode) = crate::workspace::app_state::AlignTo::from_str(s) {
                    st.align_panel.align_to = mode;
                }
            }
        }
        "align_key_object_path" => {
            st.set_align_key(parse_path_value(val));
        }
        "align_distribute_spacing" => {
            if let Some(n) = val.as_f64() { st.align_panel.distribute_spacing = n; }
        }
        "align_use_preview_bounds" => {
            if let Some(b) = val.as_bool() { st.align_panel.use_preview_bounds = b; }
        }
        // Boolean panel fields — mirrors of BooleanPanelState per
        // BOOLEAN.md §Boolean Options dialog.
        "boolean_precision" => {
            if let Some(n) = val.as_f64() {
                st.boolean_panel.precision = n;
                st.workspace_layout.boolean_options.precision = n;
                st.workspace_layout.bump();
            }
        }
        "boolean_remove_redundant_points" => {
            if let Some(b) = val.as_bool() {
                st.boolean_panel.remove_redundant_points = b;
                st.workspace_layout.boolean_options.remove_redundant_points = b;
                st.workspace_layout.bump();
            }
        }
        "boolean_divide_remove_unpainted" => {
            if let Some(b) = val.as_bool() {
                st.boolean_panel.divide_remove_unpainted = b;
                st.workspace_layout.boolean_options.divide_remove_unpainted = b;
                st.workspace_layout.bump();
            }
        }
        "boolean_apply_simplify_after_op" => {
            if let Some(b) = val.as_bool() {
                st.boolean_panel.apply_simplify_after_op = b;
                st.workspace_layout.boolean_options.apply_simplify_after_op = b;
                st.workspace_layout.bump();
            }
        }
        "boolean_simplify_precision" => {
            if let Some(n) = val.as_f64() {
                st.boolean_panel.simplify_precision = n;
                st.workspace_layout.boolean_options.simplify_precision = n;
                st.workspace_layout.bump();
            }
        }
        "last_boolean_op" => {
            if val.is_null() {
                st.boolean_panel.last_op = None;
            } else if let Some(s) = val.as_str() {
                st.boolean_panel.last_op = Some(s.to_string());
            }
        }
        // Workspace layout visibility fields are managed by the generic StateStore,
        // not directly by AppState. A set: on these keys has no effect here.
        "toolbar_visible" | "canvas_visible" | "dock_visible"
        | "canvas_maximized" | "dock_collapsed"
        | "active_tab" | "tab_count" => {}
        _ => {}
    }
}

/// Parse a JSON value into an `Option<ElementPath>`. Accepts the
/// `{"__path__": [...]}` marker used by the expression evaluator,
/// `null` for an absent path, and passes through arrays for
/// plain-list paths.
fn parse_path_value(val: &serde_json::Value) -> Option<crate::document::document::ElementPath> {
    super::align_host::path_value(val)
}

/// Apply a Properties-panel field edit to the active tab's selection, with
/// the panel's constrain-proportions lock. The edit itself is
/// `properties_host::apply_field`, which the engine calls too.
pub(crate) fn apply_properties_panel_field(
    st: &mut crate::workspace::app_state::AppState,
    key: &str,
    val: &serde_json::Value,
) {
    let constrain = st.properties_constrain;
    let Some(tab) = st.tabs.get_mut(st.active_tab) else { return };
    super::properties_host::apply_field(&mut tab.model, key, val, constrain);
}

/// As `apply_set_panel_state` but threads the action's eval ctx so
/// expressions like `param.artboard_id` resolve (ARTBOARDS.md
/// actions). When `ctx` is None, only ctx-independent expressions
/// (panel / state rollups) can resolve.
pub(crate) fn apply_set_panel_state_with_ctx(
    sps: &serde_json::Map<String, serde_json::Value>,
    st: &mut crate::workspace::app_state::AppState,
    action_ctx: Option<&serde_json::Value>,
) {
    let key = sps.get("key").and_then(|v| v.as_str()).unwrap_or("");
    // Layers panel: layers_panel_selection lives on AppState, not the
    // stroke panel. Handle here so YAML actions can clear it.
    // The Layers search string. `set_layers_search` declares
    // `set_panel_state {panel: layers, key: search_query, value: "param.query"}`
    // -- a generic effect that has existed, correct, in all three runtimes while
    // NEITHER active port dispatched the action that carries it. jas_dioxus
    // instead special-cased the widget by ID (`bind_expr == "panel.search_query"`)
    // and wrote this same field directly. Council Q3.1 stage B: the declared
    // route writes it, and the id-check goes.
    //
    // Storage stays `AppState.layers_search_query` for now; making `lp_tree`
    // read its declared `bind.search_query` is the next step and is plumbing.
    if key == "search_query" {
        let val = sps.get("value").unwrap_or(&serde_json::Value::Null);
        let resolved = if let Some(expr_str) = val.as_str() {
            // `param.query` needs the ACTION's context -- resolving against an
            // empty scope would silently store "" on every keystroke.
            let ctx = match action_ctx {
                Some(c) => c.clone(),
                None => serde_json::json!({}),
            };
            super::effects::value_to_json(&super::expr::eval(expr_str, &ctx))
        } else {
            val.clone()
        };
        st.layers_search_query = resolved.as_str().unwrap_or("").to_string();
        return;
    }
    if key == "layers_panel_selection" {
        let val = sps.get("value").unwrap_or(&serde_json::Value::Null);
        let resolved = if let Some(expr_str) = val.as_str() {
            // The ACTION's scope: `layers_panel_select` writes `[as_path(param.path)]`
            // (STATUS-jas item 38 step 3c). An empty scope read `param` as null.
            let ctx = action_ctx.cloned().unwrap_or_else(|| serde_json::json!({}));
            let result = super::expr::eval(expr_str, &ctx);
            super::effects::value_to_json(&result)
        } else {
            val.clone()
        };
        // A list of paths (markers or index lists) replaces the selection; an
        // entry that is not a path is dropped. Anything but a list writes nothing.
        if let Some(items) = resolved.as_array() {
            let paths = items.iter().filter_map(json_index_path).collect();
            if let Some(sel) = st.panel_selections_mut() {
                sel.layers = paths;
            }
        }
        return;
    }
    // Align panel keys — AlignPanelState lives on AppState, not the
    // stroke panel. Each of the four fields writes to its typed
    // slot; expression values are evaluated against the current
    // align panel state.
    if matches!(key, "align_to" | "key_object_path"
                   | "distribute_spacing_value" | "use_preview_bounds") {
        let val = sps.get("value").unwrap_or(&serde_json::Value::Null);
        let resolved = if let Some(expr_str) = val.as_str() {
            let ap = &st.align_panel;
            let panel_json = serde_json::json!({
                "align_to": ap.align_to.as_str(),
                "key_object_path": st.align_key().as_ref()
                    .map(|p| serde_json::json!({"__path__": p}))
                    .unwrap_or(serde_json::Value::Null),
                "distribute_spacing_value": ap.distribute_spacing,
                "use_preview_bounds": ap.use_preview_bounds,
            });
            let bp = &st.boolean_panel;
            let state_json = serde_json::json!({
                "align_to": ap.align_to.as_str(),
                "align_key_object_path": st.align_key().as_ref()
                    .map(|p| serde_json::json!({"__path__": p}))
                    .unwrap_or(serde_json::Value::Null),
                "align_distribute_spacing": ap.distribute_spacing,
                "align_use_preview_bounds": ap.use_preview_bounds,
                "boolean_precision": bp.precision,
                "boolean_remove_redundant_points": bp.remove_redundant_points,
                "boolean_divide_remove_unpainted": bp.divide_remove_unpainted,
                "boolean_apply_simplify_after_op": bp.apply_simplify_after_op,
                "boolean_simplify_precision": bp.simplify_precision,
                "last_boolean_op": bp.last_op.as_ref()
                    .map(|s| serde_json::Value::String(s.clone()))
                    .unwrap_or(serde_json::Value::Null),
            });
            let ctx = serde_json::json!({"panel": panel_json, "state": state_json});
            let result = super::expr::eval(expr_str, &ctx);
            super::effects::value_to_json(&result)
        } else {
            val.clone()
        };
        match key {
            "align_to" => {
                if let Some(s) = resolved.as_str() {
                    if let Some(mode) = crate::workspace::app_state::AlignTo::from_str(s) {
                        st.align_panel.align_to = mode;
                    }
                }
            }
            "key_object_path" => {
                st.set_align_key(parse_path_value(&resolved));
            }
            "distribute_spacing_value" => {
                if let Some(n) = resolved.as_f64() {
                    st.align_panel.distribute_spacing = n;
                }
            }
            "use_preview_bounds" => {
                if let Some(b) = resolved.as_bool() {
                    st.align_panel.use_preview_bounds = b;
                }
            }
            _ => {}
        }
        return;
    }
    // Properties panel constrain-proportions lock (Part B polish): a sticky
    // user toggle stored on AppState (the prop_* values are computed, so there
    // is no panel store to hold it). The set_panel_state value is the
    // "not panel.prop_constrain" expr, evaluated against the current flag.
    if key == "prop_constrain" {
        let val = sps.get("value").unwrap_or(&serde_json::Value::Null);
        let resolved = if let Some(expr) = val.as_str() {
            let ctx = serde_json::json!({"panel": {"prop_constrain": st.properties_constrain}});
            super::effects::value_to_json(&super::expr::eval(expr, &ctx))
        } else {
            val.clone()
        };
        if let Some(b) = resolved.as_bool() {
            st.properties_constrain = b;
        }
        return;
    }
    // Properties panel field edits (decision-5 Part B.2) — apply to the
    // selection. prop_* keys are display-only (fed by
    // build_live_panel_overrides from the selection), so an edit mutates the
    // selection here and the next render re-reads the new value.
    if matches!(key, "prop_x" | "prop_y" | "prop_w" | "prop_h"
                   | "prop_rotation" | "prop_shear" | "prop_opacity" | "prop_blend") {
        let val = sps.get("value").cloned().unwrap_or(serde_json::Value::Null);
        apply_properties_panel_field(st, key, &val);
        return;
    }
    // Artboards panel keys (ARTBOARDS.md §Selection semantics, §Rename).
    // Stored as AppState fields, not in a dedicated panel struct.
    if matches!(
        key,
        "artboards_panel_selection"
            | "panel_selection_anchor"
            | "renaming_artboard"
            | "reference_point"
            | "rearrange_dirty"
    ) {
        let val = sps.get("value").unwrap_or(&serde_json::Value::Null);
        // Expressions are evaluated against the active_document /
        // panel / param context already bound by the caller's YAML
        // action. Here we rebuild a compact artboard-view so
        // expressions like "[param.artboard_id]" can resolve.
        let resolved = if let Some(expr_str) = val.as_str() {
            let artboards_json: Vec<serde_json::Value> = st
                .tabs
                .get(st.active_tab)
                .map(|t| {
                    t.model
                        .document()
                        .artboards
                        .iter()
                        .enumerate()
                        .map(|(i, a)| {
                            serde_json::json!({
                                "id": a.id,
                                "name": a.name,
                                "number": i + 1,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            // `delete_empty_artboards` dispatches through THIS context, so the
            // ids it iterates must resolve here too. A `foreach` over a key
            // this map lacks does nothing and says nothing.
            let deletable_empty: Vec<serde_json::Value> = st
                .tabs
                .get(st.active_tab)
                .map(|t| {
                    crate::document::evaluated_bounds::deletable_empty_artboard_ids(
                        t.model.document())
                        .into_iter()
                        .map(serde_json::Value::String)
                        .collect()
                })
                .unwrap_or_default();
            let active_doc = serde_json::json!({
                "artboards": artboards_json,
                "artboards_panel_selection_ids": st.artboards_panel_selection(),
                "deletable_empty_artboard_ids": deletable_empty,
            });
            let panel_json = serde_json::json!({
                "artboards_panel_selection": st.artboards_panel_selection(),
                "reference_point": st.artboards_reference_point.clone(),
                "rearrange_dirty": st.artboards_rearrange_dirty,
            });
            // Seed with the action's ctx if provided (so `param.*` and
            // any `let:` bindings resolve), then overlay artboard-
            // specific panel/active_document namespaces so the
            // caller's minimal bindings win.
            let mut ctx_map = match action_ctx {
                Some(serde_json::Value::Object(m)) => m.clone(),
                _ => serde_json::Map::new(),
            };
            ctx_map.insert("panel".to_string(), panel_json);
            ctx_map.insert("state".to_string(), serde_json::Value::Object(Default::default()));
            ctx_map.insert("active_document".to_string(), active_doc);
            let ctx = serde_json::Value::Object(ctx_map);
            let result = super::expr::eval(expr_str, &ctx);
            super::effects::value_to_json(&result)
        } else {
            val.clone()
        };
        apply_artboards_panel_field(st, key, &resolved);
        return;
    }
    // ── Panel-named writes ────────────────────────────────────────────────
    // Everything above dispatches on the effect's `key` ALONE, which is why the
    // `panel:` the effect declares had never been read: a `set_panel_state
    // {panel: brushes, key: view_mode}` matched no arm and fell through to the
    // STROKE panel below, so this app stored no Brushes panel state at all and
    // every Brushes check mark evaluated the declared default forever. Two
    // panels even declare the SAME key (`thumbnail_size`, in brushes.yaml and
    // swatches.yaml), so a key-only dispatch cannot tell them apart in
    // principle.
    //
    // A panel-named write goes to that panel: into the typed `AppState` slot
    // when this app keeps one (`panel_menu::typed_panel_slot_keys`), otherwise
    // into the generic per-panel table — the reference's `StateStore.set_panel`
    // and JasSwift's shared panel store, in this app. `panel: stroke` is
    // deliberately excluded: the stroke panel IS the fall-through below, which
    // resolves against its own live values and re-applies the edited field to
    // the selection.
    if let Some(raw_panel) = sps.get("panel").and_then(|v| v.as_str()) {
        let content_id = crate::panels::panel_menu::panel_content_id(raw_panel);
        if content_id != "stroke_panel_content" {
            // The value is an expression over the TARGET panel's own live
            // scope: `solo_layers_type_filter` reads `panel.type_filter` to
            // decide whether the click solos or unsolos. Resolving it against
            // the caller's ctx (whose `panel` is whatever panel was active)
            // would answer about the wrong panel.
            let val = sps.get("value").unwrap_or(&serde_json::Value::Null);
            let resolved = if let Some(expr_str) = val.as_str() {
                let mut ctx = match action_ctx {
                    Some(serde_json::Value::Object(m)) => m.clone(),
                    _ => serde_json::Map::new(),
                };
                let panel_ctx = crate::panels::panel_menu::panel_menu_ctx(&content_id, st);
                if let Some(panel) = panel_ctx.get("panel") {
                    ctx.insert("panel".to_string(), panel.clone());
                }
                let ctx = serde_json::Value::Object(ctx);
                super::effects::value_to_json(&super::expr::eval(expr_str, &ctx))
            } else {
                val.clone()
            };
            if !apply_typed_panel_slot(st, &content_id, key, &resolved) {
                st.panel_state
                    .entry(content_id.clone())
                    .or_insert_with(|| {
                        crate::interpreter::workspace::Workspace::load()
                            .map(|ws| ws.panel_state_defaults(&content_id).into_iter().collect())
                            .unwrap_or_default()
                    })
                    .insert(key.to_string(), resolved);
            }
            return;
        }
    }
    let val = sps.get("value").unwrap_or(&serde_json::Value::Null);
    // Evaluate expression values
    let resolved = if let Some(expr_str) = val.as_str() {
        // Build minimal eval context
        let sp = &st.stroke_panel;
        let panel_json = serde_json::json!({
            "cap": sp.cap, "join": sp.join, "miter_limit": sp.miter_limit,
            "align_stroke": sp.align, "dashed": sp.dashed,
            "dash_1": sp.dash_1, "gap_1": sp.gap_1,
            "weight": sp.weight,
            "start_arrowhead": sp.start_arrowhead, "end_arrowhead": sp.end_arrowhead,
            "start_arrowhead_scale": sp.start_arrowhead_scale,
            "end_arrowhead_scale": sp.end_arrowhead_scale,
            "link_arrowhead_scale": sp.link_arrowhead_scale,
            "arrow_align": sp.arrow_align, "profile": sp.profile,
            "profile_flipped": sp.profile_flipped,
            "dash_align_anchors": sp.dash_align_anchors,
        });
        // The ACTION's ctx underneath (`param`, `state`, ...), the panel's
        // live values on top, exactly as the panel-named arm above builds
        // it. This ctx used to be `{panel, state: {}}` alone, so a value
        // naming the action's parameter -- `set_stroke_cap`'s "param.cap",
        // `set_stroke_join`'s "param.join" -- resolved to null, the field
        // kept the typed slot's default, and the apply below wrote THAT
        // default (butt, miter) onto the selection. Found by the action
        // corpus's first stroke cases (2026-10-10).
        let mut ctx = match action_ctx {
            Some(serde_json::Value::Object(m)) => m.clone(),
            _ => serde_json::Map::new(),
        };
        ctx.insert("panel".to_string(), panel_json);
        ctx.entry("state".to_string()).or_insert_with(|| serde_json::json!({}));
        let ctx = serde_json::Value::Object(ctx);
        let result = super::expr::eval(expr_str, &ctx);
        super::effects::value_to_json(&result)
    } else {
        val.clone()
    };
    set_stroke_field(&mut st.stroke_panel, key, &resolved);
    // No default-stroke pre-sync: the weight now lands on the panel state
    // like every other field, and the apply propagates it to both defaults
    // through the width group.
    // Propagate the edited field to the selected elements. The apply is
    // field-scoped (it writes only this key's group), and keys that own
    // no element attribute are a no-op inside it.
    st.apply_stroke_panel_to_selection(key);
}

/// Route a panel-named `set_panel_state` write into the typed `AppState` slot
/// this app keeps for it, returning whether it was claimed.
///
/// The write-side twin of `panels::panel_menu::live_panel_state`: that function
/// says where a declared panel key is READ from, this one says where it is
/// WRITTEN to, and `typed_panel_slot_keys` is the two lists' shared census.
/// Anything not claimed here lands in the generic `AppState::panel_state`
/// table, which is the default and the reference's own semantics; these arms
/// exist only because this app already keeps these seven values somewhere its
/// panel bodies render from.
fn apply_typed_panel_slot(
    st: &mut crate::workspace::app_state::AppState,
    content_id: &str,
    key: &str,
    resolved: &serde_json::Value,
) -> bool {
    match (content_id, key) {
        // The Opacity menu's four panel-local toggles (row 174): the panel body
        // and the menu's checks read `AppState.opacity_panel`.
        ("opacity_panel_content",
         "thumbnails_hidden" | "options_shown" | "new_masks_clipping" | "new_masks_inverted") => {
            set_opacity_field(&mut st.opacity_panel, key, resolved);
            true
        }
        // The Character menu's toggles (row 174): the same write the panel's
        // own toggles make, which applies the field to the selection.
        ("character_panel_content",
         "snap_to_glyph_visible" | "all_caps" | "small_caps" | "superscript" | "subscript") => {
            commit_panel_field(st, Some(PanelKind::Character), key, resolved);
            true
        }
        ("color_panel_content", "mode") => {
            if let Some(mode) = resolved
                .as_str()
                .and_then(crate::workspace::color_panel_view::ColorMode::from_slug)
            {
                st.color_panel_mode = mode;
            }
            true
        }
        ("swatches_panel_content", "thumbnail_size") => {
            if let Some(s) = resolved.as_str() {
                st.swatches_panel.thumbnail_size = s.to_string();
            }
            true
        }
        // The open libraries the panel body draws (`toggle_swatch_library_open`).
        ("swatches_panel_content", "open_libraries") => {
            if resolved.is_array() {
                st.swatches_panel.open_libraries = resolved.clone();
            }
            true
        }
        ("symbols_panel_content", "selected_symbol") => {
            st.symbols_selected = resolved.as_str().map(|s| s.to_string());
            true
        }
        ("concepts_panel_content", "selected_concept") => {
            st.concepts_selected = resolved.as_str().map(|s| s.to_string());
            true
        }
        ("layers_panel_content", "type_filter") => {
            if let Some(items) = resolved.as_array() {
                st.layers_type_filter =
                    items.iter().filter_map(|v| v.as_str().map(String::from)).collect();
            }
            true
        }
        // The Layers twirl and rename row (STATUS-jas item 38): paths, as the
        // tree draws them. An entry that is not a path is dropped.
        ("layers_panel_content", "collapsed_paths") => {
            if let Some(items) = resolved.as_array() {
                if let Some(v) = st.panel_view_mut() {
                    v.layers_collapsed = items.iter().filter_map(json_index_path).collect();
                }
            }
            true
        }
        ("layers_panel_content", "renaming_element") => {
            if let Some(v) = st.panel_view_mut() {
                v.layers_renaming = json_index_path(resolved);
            }
            true
        }
        // The Layers solo (STATUS-jas row 473): one document's row and the
        // visibilities it saved, so they live on the tab, as written.
        ("layers_panel_content", "solo_path") => {
            if let Some(v) = st.panel_view_mut() {
                v.layers_solo_path = Some(resolved.clone());
            }
            true
        }
        ("layers_panel_content", "solo_saved") => {
            if let Some(v) = st.panel_view_mut() {
                v.layers_solo_saved = Some(resolved.clone());
            }
            true
        }
        _ => false,
    }
}

/// A path as panel state holds one: a list of child indices, or the store's
/// `{"__path__": [..]}` marker. An index may arrive as a float (`1.0`, how
/// the expression layer writes a number); a fraction or a negative is not an
/// index, and anything else is not a path.
fn json_index_path(v: &serde_json::Value) -> Option<Vec<usize>> {
    let items = v.get("__path__").unwrap_or(v).as_array()?;
    items
        .iter()
        .map(|i| i.as_f64().filter(|n| *n >= 0.0 && n.fract() == 0.0).map(|n| n as usize))
        .collect()
}

/// Get a stroke panel field as a JSON value.
fn get_stroke_field(sp: &crate::workspace::app_state::StrokePanelState, key: &str) -> serde_json::Value {
    use serde_json::Value as J;
    match key {
        "cap" => J::String(sp.cap.clone()),
        "join" => J::String(sp.join.clone()),
        "miter_limit" => serde_json::json!(sp.miter_limit),
        "align_stroke" => J::String(sp.align.clone()),
        "dashed" => J::Bool(sp.dashed),
        "dash_1" => serde_json::json!(sp.dash_1),
        "gap_1" => serde_json::json!(sp.gap_1),
        "dash_2" => sp.dash_2.map_or(J::Null, |v| serde_json::json!(v)),
        "gap_2" => sp.gap_2.map_or(J::Null, |v| serde_json::json!(v)),
        "dash_3" => sp.dash_3.map_or(J::Null, |v| serde_json::json!(v)),
        "gap_3" => sp.gap_3.map_or(J::Null, |v| serde_json::json!(v)),
        "start_arrowhead" => J::String(sp.start_arrowhead.clone()),
        "end_arrowhead" => J::String(sp.end_arrowhead.clone()),
        "start_arrowhead_scale" => serde_json::json!(sp.start_arrowhead_scale),
        "end_arrowhead_scale" => serde_json::json!(sp.end_arrowhead_scale),
        "link_arrowhead_scale" => J::Bool(sp.link_arrowhead_scale),
        "arrow_align" => J::String(sp.arrow_align.clone()),
        "profile" => J::String(sp.profile.clone()),
        "profile_flipped" => J::Bool(sp.profile_flipped),
        "dash_align_anchors" => J::Bool(sp.dash_align_anchors),
        "weight" => serde_json::json!(sp.weight),
        _ => J::Null,
    }
}

/// Set a stroke panel field from a JSON value.
/// Write a Character-panel field from a YAML-interpreted value. Keys
/// match the panel-local state declared in `workspace/panels/
/// character.yaml`. Unknown keys are silently ignored (mirrors
/// `set_stroke_field`).
fn set_character_field(
    cp: &mut crate::workspace::app_state::CharacterPanelState,
    key: &str,
    val: &serde_json::Value,
) {
    match key {
        "font_family"          => { if let Some(s) = val.as_str() { cp.font_family = s.into(); } }
        "style_name"           => { if let Some(s) = val.as_str() { cp.style_name = s.into(); } }
        "font_size"            => { if let Some(n) = val.as_f64() { cp.font_size = n; } }
        "leading"              => { if let Some(n) = val.as_f64() { cp.leading = n; } }
        "kerning"              => {
            // Accept either a string (named mode or numeric literal) or
            // a raw number (from the legacy number_input code path).
            if let Some(s) = val.as_str() { cp.kerning = s.into(); }
            else if let Some(n) = val.as_f64() { cp.kerning = n.to_string(); }
        }
        "tracking"             => { if let Some(n) = val.as_f64() { cp.tracking = n; } }
        "vertical_scale"       => { if let Some(n) = val.as_f64() { cp.vertical_scale = n; } }
        "horizontal_scale"     => { if let Some(n) = val.as_f64() { cp.horizontal_scale = n; } }
        "baseline_shift"       => { if let Some(n) = val.as_f64() { cp.baseline_shift = n; } }
        "character_rotation"   => { if let Some(n) = val.as_f64() { cp.character_rotation = n; } }
        "all_caps"             => { if let Some(b) = val.as_bool() { cp.all_caps = b; } }
        "small_caps"           => { if let Some(b) = val.as_bool() { cp.small_caps = b; } }
        "superscript"          => { if let Some(b) = val.as_bool() { cp.superscript = b; } }
        "subscript"            => { if let Some(b) = val.as_bool() { cp.subscript = b; } }
        "underline"            => { if let Some(b) = val.as_bool() { cp.underline = b; } }
        "strikethrough"        => { if let Some(b) = val.as_bool() { cp.strikethrough = b; } }
        "language"             => { if let Some(s) = val.as_str() { cp.language = s.into(); } }
        "anti_aliasing"        => { if let Some(s) = val.as_str() { cp.anti_aliasing = s.into(); } }
        "snap_to_glyph_visible"=> { if let Some(b) = val.as_bool() { cp.snap_to_glyph_visible = b; } }
        "snap_baseline"        => { if let Some(b) = val.as_bool() { cp.snap_baseline = b; } }
        "snap_x_height"        => { if let Some(b) = val.as_bool() { cp.snap_x_height = b; } }
        "snap_glyph_bounds"    => { if let Some(b) = val.as_bool() { cp.snap_glyph_bounds = b; } }
        "snap_proximity_guides"=> { if let Some(b) = val.as_bool() { cp.snap_proximity_guides = b; } }
        "snap_angular_guides"  => { if let Some(b) = val.as_bool() { cp.snap_angular_guides = b; } }
        "snap_anchor_point"    => { if let Some(b) = val.as_bool() { cp.snap_anchor_point = b; } }
        _ => {}
    }
}

fn set_stroke_field(sp: &mut crate::workspace::app_state::StrokePanelState, key: &str, val: &serde_json::Value) {
    sp.set_field(key, val);
}

/// Write a single Opacity-panel field from a YAML-interpreted value. Keys
/// match the panel-local state declared in `workspace/panels/opacity.yaml`.
/// Unknown keys are silently ignored (mirrors `set_stroke_field`). The
/// `blend_mode` key accepts a snake_case BlendMode id (e.g. `"color_burn"`);
/// the `opacity` key accepts a number in the 0-100 percent range.
fn set_opacity_field(
    op: &mut crate::workspace::app_state::OpacityPanelState,
    key: &str,
    val: &serde_json::Value,
) {
    use crate::geometry::element::BlendMode;
    match key {
        "blend_mode" => {
            if let Some(s) = val.as_str() {
                if let Ok(m) = serde_json::from_value::<BlendMode>(serde_json::json!(s)) {
                    op.blend_mode = m;
                }
            }
        }
        "opacity" => {
            if let Some(n) = val.as_f64() {
                op.opacity = n.clamp(0.0, 100.0);
            }
        }
        "thumbnails_hidden" => { if let Some(b) = val.as_bool() { op.thumbnails_hidden = b; } }
        "options_shown" => { if let Some(b) = val.as_bool() { op.options_shown = b; } }
        "new_masks_clipping" => { if let Some(b) = val.as_bool() { op.new_masks_clipping = b; } }
        "new_masks_inverted" => { if let Some(b) = val.as_bool() { op.new_masks_inverted = b; } }
        _ => {}
    }
}

/// Update a single paragraph panel field. Mutual exclusion side
/// effects: writing one alignment radio clears the other six;
/// writing a non-empty bullets value clears numbered_list (and vice
/// versa). Phase 4 setter; called from widget onchange handlers and
/// the toggle_hanging_punctuation action.
/// Write ONE Paragraph panel field. **W2b-7: the law is the ungated host's**
/// — the radio group and the bullets ↔ numbered-list exclusion are stated once,
/// in `paragraph_host::ParagraphPanelState::set_field`, and this is the web
/// path's door to it. Kept as a free function so its twenty call sites did not
/// move.
fn set_paragraph_field(
    pp: &mut crate::workspace::app_state::ParagraphPanelState,
    key: &str,
    val: &serde_json::Value,
) {
    pp.set_field(key, val);
}

/// Build an expression evaluation context from AppState + action params.
/// Build the outer scope to pass into `dialog_view::open_dialog_with_outer`
/// and `DialogState::eval_context_with_outer`. Exposes the panel +
/// active_document namespaces that dialog init / get / set
/// expressions may reference (most notably the Artboard Options
/// Dialogue's x_rp / y_rp reference-point transforms).
pub(crate) fn build_dialog_outer_scope(
    st: &crate::workspace::app_state::AppState,
) -> serde_json::Value {
    // Panel scope: only the artboards panel fields are exposed today
    // since that's the only dialog with panel-referencing init /
    // prop expressions. Extend as new dialogs need it.
    let panel = serde_json::json!({
        "reference_point": st.artboards_reference_point.clone(),
        "artboards_panel_selection": st.artboards_panel_selection(),
    });
    serde_json::json!({
        "panel": panel,
        "active_document": build_active_document_view(st),
        "data": {
            "swatch_libraries": st.swatch_libraries.clone(),
            "brush_libraries": st.brush_libraries.clone(),
            "gradient_libraries": st.gradient_libraries.clone(),
        },
    })
}

/// Mirror the currently open dialog's evaluated fields into `eval_ctx["dialog"]`
/// (or remove it when no dialog is open) so action effects such as
/// `open_dialog.params: { brush_name: "dialog.brush_name" }` read the active
/// dialog's live fields, including after a mid-batch `close_dialog` pops back
/// to a parent dialog.
fn sync_dialog_into_ctx(
    eval_ctx: &mut serde_json::Value,
    dialog: Option<&super::dialog_state::DialogState>,
    st: &crate::workspace::app_state::AppState,
) {
    let Some(root) = eval_ctx.as_object_mut() else { return };
    if let Some(ds) = dialog {
        let outer = build_dialog_outer_scope(st);
        let dialog_map = ds.eval_context_with_outer(Some(&outer));
        root.insert("dialog".to_string(), serde_json::Value::Object(dialog_map));
    } else {
        root.remove("dialog");
    }
}

fn build_appstate_ctx(
    params: &serde_json::Map<String, serde_json::Value>,
    st: &crate::workspace::app_state::AppState,
) -> serde_json::Value {
    let tool_name = st.active_tool.panel_state_name();
    // SELECTION-AWARE, and it has to be: an action's `state.fill_color` asks
    // about the paint the click will CHANGE, and with something selected that
    // is the SELECTION's paint, not the app default's. Clicking Solid on a
    // stroke-only shape used to read `st.app_default_fill` alone — white —
    // so `set_fill_type_solid`'s `state.fill_color == null` guard was false
    // and the click was a silent no-op, while JasSwift (whose action ctx is
    // the same selection-aware map its panels render against) painted the
    // selection black. One fact, two answers; JYH ruled Swift right
    // (COLORTIERS). `action_fill_stroke_values` is that one source — the
    // panel-render reader's `live_fill_stroke_values` composed with the
    // workspace defaults — so all three outcomes agree here and there:
    // a colour / an explicit null for None / the declared default standing
    // for Mixed.
    let (fill_color, stroke_color) =
        crate::workspace::dock_panel::action_fill_stroke_values(st);
    // Expose every stroke-panel field that appears in YAML state.*
    // expressions (workspace/panels/stroke.yaml's state map at the
    // bottom of the file enumerates them). Without these,
    // "not state.stroke_dashed" evaluates against a null and toggling
    // is impossible. See AppState::stroke_panel for the canonical
    // source of truth on these values.
    let sp = &st.stroke_panel;
    let stroke_width = st.app_default_stroke.as_ref()
        .map(|s| s.width).unwrap_or(1.0);
    let state = serde_json::json!({
        "fill_on_top": st.fill_on_top,
        "fill_color": fill_color,
        "stroke_color": stroke_color,
        "active_tool": tool_name,
        // Tab bookkeeping — read by menu `enabled_when` (e.g.
        // "state.tab_count > 0") and the new_document action's
        // active_tab assignment. Without these the expressions evaluate
        // against null and silently disable items / no-op.
        "tab_count": st.tabs.len(),
        "active_tab": st.active_tab,
        "stroke_width": stroke_width,
    });
    let mut state = state;
    if let Some(m) = state.as_object_mut() {
        m.extend(crate::workspace::dock_panel::stroke_state_entries(sp));
        // Per-document values for workspace/state.yaml keys with no typed slot
        // on AppState (tool options, etc.); a value the map computes wins.
        if let Some(tab) = st.tab() {
            for (k, v) in &tab.state {
                m.entry(k.clone()).or_insert_with(|| v.clone());
            }
        }
        // The Boolean panel's options, from their home (`set_app_state_field`
        // writes them to `st.boolean_panel`), as the panel guards read them.
        // Until 2026-10-13 they were absent here, so `open_boolean_options`
        // passed all five to its dialog as null (the action corpus's
        // `expected_dialog`, census lever 2).
        let bp = &st.boolean_panel;
        m.insert("boolean_precision".into(), serde_json::json!(bp.precision));
        m.insert("boolean_remove_redundant_points".into(), serde_json::json!(bp.remove_redundant_points));
        m.insert("boolean_divide_remove_unpainted".into(), serde_json::json!(bp.divide_remove_unpainted));
        m.insert("boolean_apply_simplify_after_op".into(), serde_json::json!(bp.apply_simplify_after_op));
        m.insert("boolean_simplify_precision".into(), serde_json::json!(bp.simplify_precision));
        // The Align panel's four state mirrors, from their home
        // (`st.align_panel`, written by `set_app_state_field`). Until
        // 2026-10-14 they were absent here, so Use Preview Bounds' toggle,
        // `not state.align_use_preview_bounds`, read `not null` and a second
        // press could not turn it off.
        let ap = &st.align_panel;
        m.insert("align_to".into(), serde_json::json!(ap.align_to.as_str()));
        m.insert("align_key_object_path".into(), st.align_key().as_ref()
            .map(|p| serde_json::json!({"__path__": p}))
            .unwrap_or(serde_json::Value::Null));
        m.insert("align_distribute_spacing".into(), serde_json::json!(ap.distribute_spacing));
        m.insert("align_use_preview_bounds".into(), serde_json::json!(ap.use_preview_bounds));
    }
    // Panel namespace: expose layers_panel_selection as a list of path
    // markers so YAML actions (delete/duplicate_layer_selection) can
    // iterate it.
    let sel_paths: Vec<serde_json::Value> = st.layers_panel_selection().iter()
        .map(|p| serde_json::json!({
            "__path__": p.iter().map(|&i| i as u64).collect::<Vec<_>>()
        }))
        .collect();
    // The isolation stack, the same markers: exit_isolation_to_level pops
    // `length - level_index` levels of it (the pop arm writes this tab's stack).
    let isolation: Vec<serde_json::Value> = st.isolation_stack().iter()
        .map(|p| serde_json::json!({
            "__path__": p.iter().map(|&i| i as u64).collect::<Vec<_>>()
        }))
        .collect();
    // The Layers twirl and rename state, the same markers, so an action's
    // `tree_visible_rows(..., panel.collapsed_paths, ..., panel.renaming_element)`
    // sees the rows the tree draws. Without them a Shift-click range ran over
    // every row as if nothing were collapsed (a collapsed group's children
    // joined the range), where the reference and Swift skip them.
    let marker = |p: &Vec<usize>| serde_json::json!({
        "__path__": p.iter().map(|&i| i as u64).collect::<Vec<_>>()
    });
    let collapsed: Vec<serde_json::Value> = st.layers_collapsed_paths().iter().map(marker).collect();
    let renaming = st.layers_renaming().as_ref().map(marker).unwrap_or(serde_json::Value::Null);
    // The Layers solo's two keys (`solo_element_visibility`), the SHOWN
    // document's (row 473), so a second Option-click on the soloed row sees
    // `panel.solo_path` and restores that document's rows.
    let solo_path = st.layers_solo_path();
    let solo_saved = st.layers_solo_saved();
    let panel = serde_json::json!({
        "solo_path": solo_path,
        "solo_saved": solo_saved,
        "layers_panel_selection": sel_paths,
        "collapsed_paths": collapsed,
        "renaming_element": renaming,
        "isolation_stack": isolation,
        // Symbols panel: the panel-selected master id (or null). Needed so
        // the symbols actions' enabled_when ("panel.selected_symbol != null")
        // resolves when fired from the panel menu / dispatch path.
        "selected_symbol": st.symbols_selected.clone()
            .map(serde_json::Value::String)
            .unwrap_or(serde_json::Value::Null),
        // Concepts panel: the panel-selected concept id (or null), which
        // `place_concept_instance` reads (`panel.selected_concept`).
        "selected_concept": st.concepts_selected.clone()
            .map(serde_json::Value::String)
            .unwrap_or(serde_json::Value::Null),
    });
    let mut ctx = serde_json::Map::new();
    ctx.insert("state".to_string(), state);
    ctx.insert("panel".to_string(), panel);
    ctx.insert("active_document".to_string(), build_active_document_view(st));
    // Expose preferences.* so YAML expressions like
    // preferences.viewport.zoom_step resolve against the workspace
    // YAML defaults. Used by the View actions (zoom_in, fit_*, etc.)
    // and the Zoom tool's gesture handlers.
    let prefs = crate::interpreter::preferences::current();
    ctx.insert("preferences".to_string(), prefs);
    // The data namespace, from this app's homes for it, as the reference's
    // and the engine's action contexts carry it: Swatch Options reads the
    // selected swatch from `data.swatch_libraries` when it opens.
    ctx.insert("data".to_string(), serde_json::json!({
        "swatch_libraries": st.swatch_libraries.clone(),
        "brush_libraries": st.brush_libraries.clone(),
        "gradient_libraries": st.gradient_libraries.clone(),
    }));
    if !params.is_empty() {
        ctx.insert("param".to_string(), serde_json::Value::Object(params.clone()));
    }
    serde_json::Value::Object(ctx)
}

/// Build the active_document ctx namespace (Phase 3 §7.2).
/// Exposes top_level_layers (list of dicts with path, name, common, ...)
/// and top_level_layer_paths (list of paths). Also computed properties
/// used by new_layer: next_layer_name, new_layer_insert_index.



pub(crate) fn build_active_document_view(
    st: &crate::workspace::app_state::AppState,
) -> serde_json::Value {
    use crate::geometry::element::{Element, Visibility};
    use std::collections::HashSet;
    let Some(tab) = st.tabs.get(st.active_tab) else {
        let mut empty = serde_json::json!({
            "top_level_layers": [],
            "top_level_layer_paths": [],
            "next_layer_name": "Layer 1",
            "new_layer_insert_index": 0,
            "layers_panel_selection_count": 0,
            "has_selection": false,
            "selection_count": 0,
            "selection_has_compound_shape": false,
            "element_selection": [],
            "artboards": [],
            "artboard_options": {
                "fade_region_outside_artboard": true,
                "update_while_dragging": true,
            },
            "document_setup": {
                "bleed_top": 0.0,
                "bleed_right": 0.0,
                "bleed_bottom": 0.0,
                "bleed_left": 0.0,
                "bleed_uniform": true,
                "show_images_outline": false,
                "highlight_substituted_glyphs": false,
                "grid_size": 72.0,
                "grid_color": "#cccccc",
                "paper_color": "#ffffff",
                "simulate_colored_paper": false,
                "transparency_flattener_preset": "medium_resolution",
                "discard_white_overprint": false,
            },
            "print_preferences": {
                "preset_name": "[Default]",
                "printer_name": serde_json::Value::Null,
                "copies": 1,
                "collate": false,
                "reverse_order": false,
                "artboard_range_mode": "all",
                "artboard_range": "",
                "ignore_artboards": false,
                "skip_blank_artboards": false,
                "media_size": "defined_by_driver",
                "media_width": 612.0,
                "media_height": 792.0,
                "orientation": "portrait",
                "auto_rotate": true,
                "transverse": false,
                "print_layers": "visible_printable",
                "placement_x": 0.0,
                "placement_y": 0.0,
                "scaling_mode": "do_not_scale",
                "custom_scale": 100.0,
                "tile_overlap_h": 0.0,
                "tile_overlap_v": 0.0,
                "tile_range": "",
                "marks_and_bleed": crate::interpreter::document_views::marks_and_bleed_view(
                    &crate::document::print_preferences::MarksAndBleed::default(),
                ),
                "output": crate::interpreter::document_views::output_view(
                    &crate::document::print_preferences::Output::default(),
                ),
                "graphics": crate::interpreter::document_views::graphics_view(
                    &crate::document::print_preferences::Graphics::default(),
                ),
                "color_management": crate::interpreter::document_views::color_management_view(
                    &crate::document::print_preferences::ColorManagement::default(),
                ),
                "advanced": crate::interpreter::document_views::advanced_view(
                    &crate::document::print_preferences::Advanced::default(),
                ),
            },
            "artboards_count": 0,
            "next_artboard_name": "Artboard 1",
            "current_artboard_id": serde_json::Value::Null,
            "current_artboard": {},
            // Empty, not absent: a `foreach` over a MISSING key and one over an
            // empty list are different failures, and only one of them is quiet.
            "deletable_empty_artboard_ids": [],
            "artboards_panel_selection_ids": st.artboards_panel_selection(),
            "artboards_panel_anchor": st.artboards_panel_anchor()
                .map(serde_json::Value::String)
                .unwrap_or(serde_json::Value::Null),
            "zoom_level": 1.0,
            "view_offset_x": 0.0,
            "view_offset_y": 0.0,
        });
        // Inserted outside the json! literal to keep the macro under the
        // recursion limit (the no-tab object is already at the ceiling).
        if let serde_json::Value::Object(m) = &mut empty {
            m.insert("symbols".to_string(), serde_json::json!([]));
            // The layers-panel rollups (see the tab branch): no document,
            // so no item is a container, none is a group, and none is groupable.
            m.insert("layers_panel_selection_is_container".to_string(), serde_json::Value::Bool(false));
            m.insert("layers_panel_selection_has_group".to_string(), serde_json::Value::Bool(false));
            m.insert("layers_panel_selection_groupable".to_string(), serde_json::Value::Bool(false));
            // The Layers menu's toggle-all facts: no layers, all false.
            for (k, v) in super::document_views::layer_facts(&[]) {
                m.insert(k.to_string(), serde_json::Value::Bool(v));
            }
            // The Brushes panel's two gates (W2b-18): nothing is selected.
            m.insert("selection_has_brushed_stroke".to_string(), serde_json::Value::Bool(false));
            m.insert("selection_is_single_brushed_stroke".to_string(), serde_json::Value::Bool(false));
            m.insert("selection_brush_library".to_string(), serde_json::Value::Null);
            m.insert("selection_brush_slug".to_string(), serde_json::Value::Null);
            // Nothing is selected, so a delete strands nothing.
            m.insert("selection_orphan_count".to_string(), serde_json::Value::from(0));
            // No document: a Layers delete strands nothing either (row 327).
            m.insert("layers_panel_selection_orphan_count".to_string(), serde_json::Value::from(0));
            // No document: no masters to count.
            m.insert("symbol_usage".to_string(), serde_json::json!({}));
            // No document: no recent colours (`active_document.recent_colors`).
            m.insert("recent_colors".to_string(), serde_json::Value::Array(vec![]));
            // No document: nothing to save (`runtime_contexts.yaml` defaults).
            m.insert("is_modified".to_string(), serde_json::Value::Bool(false));
            m.insert("any_modified".to_string(), serde_json::Value::Bool(false));
            m.insert("has_filename".to_string(), serde_json::Value::Bool(false));
            m.insert("filename".to_string(), serde_json::Value::String(String::new()));
            // No document: every paragraph field at its declared default
            // (`runtime_contexts.yaml`), built through `paragraph_dialog_values`
            // on a document with nothing selected so the two cannot drift.
            m.insert(
                "paragraph_wrappers".to_string(),
                serde_json::Value::Object(
                    crate::interpreter::paragraph_host::paragraph_dialog_values(
                        &crate::document::document::Document::default(),
                    ),
                ),
            );
        }
        return empty;
    };
    let anchor = st.artboards_panel_anchor();
    let mut view = crate::interpreter::document_views::active_document_view(
        &tab.model,
        st.layers_panel_selection(),
        st.artboards_panel_selection(),
        anchor.as_deref(),
    );
    // Over every open tab, not only the active one (`quit`'s question).
    view["any_modified"] = serde_json::Value::Bool(st.tabs.iter().any(|t| t.model.is_modified()));
    view
}

/// Execute one YAML effect against AppState, returning any deferred dialog effects.
/// Run a list of YAML effects with lexical scope threading (Phase 3).
/// Each `let:` extends scope for subsequent siblings in the same list;
/// nested lists (then/else/do) get their own scope that doesn't leak.
fn run_yaml_effects(
    effects: &[serde_json::Value],
    ctx_in: &serde_json::Value,
    st: &mut crate::workspace::app_state::AppState,
) -> Vec<serde_json::Value> {
    run_yaml_effects_named(effects, ctx_in, st, None)
}

/// Generic hook: after a bound input widget commits its value via the
/// native two-way write, run any `event: commit` behavior it declares.
/// This is what makes a widget's commit do more than the bare field
/// write — e.g. the Stroke panel's linked arrowhead-scale mirror
/// (stroke.yaml Row 8), which copies the edited scale onto the other
/// scale when the chain is active. Deliberately field-agnostic: the
/// guard/effects live in the YAML (the purpose-built `if:` + set /
/// set_panel_state effects), not in per-panel Rust.
///
/// `render_ctx` is the widget's render-time eval context (its `panel` /
/// `state` scopes). The just-committed `field` / `committed` value are
/// patched into a clone so guards and value expressions read the new
/// value, and `event.value` is exposed for behaviors that want it. The
/// native write already ran, so the port state is current; this only
/// runs the extra declared effects. No-op when there is no commit
/// behavior (the common case).
/// Resolve a behavior's declared `params` against a context.
///
/// EXTRACTED, not copied. These rules were inline in
/// `build_mouse_event_handler` and nowhere else, so wiring a second behavior
/// site needed them in two places -- and a resolution rule written twice is the
/// hazard this project has spent the week naming. Both callers use this now.
///
/// The `Null` arm's bare-identifier fallback is load-bearing and easy to lose:
/// YAML `{ tool: selection }` means the STRING "selection", not a lookup of an
/// undefined `selection`.
fn resolve_behavior_params(
    decl: &serde_json::Map<String, serde_json::Value>,
    ctx: &serde_json::Value,
) -> serde_json::Map<String, serde_json::Value> {
    let mut out = serde_json::Map::new();
    for (k, v) in decl {
        let Some(expr_str) = v.as_str() else {
            out.insert(k.clone(), v.clone());
            continue;
        };
        match expr::eval(expr_str, ctx) {
            Value::Color(c) => { out.insert(k.clone(), serde_json::Value::String(c)); }
            Value::Str(sv) => { out.insert(k.clone(), serde_json::Value::String(sv)); }
            Value::Number(n) => { out.insert(k.clone(), serde_json::json!(n)); }
            Value::Bool(b) => { out.insert(k.clone(), serde_json::json!(b)); }
            Value::Null => {
                if expr_str.chars().all(|c| c.is_alphanumeric() || c == '_')
                    && !expr_str.is_empty()
                {
                    out.insert(k.clone(), serde_json::Value::String(expr_str.to_string()));
                } else {
                    out.insert(k.clone(), serde_json::Value::Null);
                }
            }
            Value::List(l) => { out.insert(k.clone(), serde_json::Value::Array(l)); }
            Value::Path(indices) => {
                out.insert(k.clone(), serde_json::json!({
                    "__path__": indices.iter().map(|&i| i as u64).collect::<Vec<_>>()
                }));
            }
            Value::Closure { .. } => { out.insert(k.clone(), serde_json::Value::Null); }
        }
    }
    out
}

/// The context a text input's behavior is evaluated against: the render context
/// with the widget's own bound field already holding the value being committed,
/// plus `event.value`.
///
/// Separated out so the trap can be TESTED. `lp_search_input` declares
/// `params: { query: "panel.search_query" }` -- naming the field it is itself
/// editing -- so without this patch the declared parameter resolves to the
/// PREVIOUS keystroke and search lags by one, while every test that dispatches
/// the action directly still passes.
fn patch_ctx_for_input(
    render_ctx: &serde_json::Value,
    field: &str,
    committed: &serde_json::Value,
) -> serde_json::Value {
    let mut cs = render_ctx.clone();
    if let serde_json::Value::Object(root) = &mut cs {
        // An empty field is a computed bind (commit_computed_bind): there is
        // no panel key to patch, only `event.value`.
        if let (false, Some(serde_json::Value::Object(p))) = (field.is_empty(), root.get_mut("panel")) {
            p.insert(field.to_string(), committed.clone());
        }
        root.insert("event".into(), serde_json::json!({ "value": committed }));
    }
    cs
}

/// Deliver a `keydown` or `blur` to a `text_input`'s declared behaviors
/// (WIDGET_EVENTS.md, "Typing in a text field"; the reference's `text_entry`,
/// the Mac's `WidgetEvent.textEntry`). `event.value` is the field's `text`
/// (for `keydown`, the text before the key acts); `event.key` names the key on
/// `keydown` only. Only this event's own behaviors run, each under its
/// `condition`. None is a commit, and no bind is written. A row's names (`ab`)
/// come from `render_ctx`, as a click's do.
///
/// Row 179: the Artboards rename field reached these only through an
/// id check on `ap_name_edit` that filled `confirm_artboard_rename`'s params
/// by hand and ignored the blur's declared `condition`.
fn run_text_entry_behavior(
    el: &serde_json::Value,
    text: &str,
    key: Option<&str>,
    render_ctx: &serde_json::Value,
    st: &mut crate::workspace::app_state::AppState,
    event: &str,
) {
    let behaviors: Vec<&serde_json::Value> = el.get("behavior").and_then(|b| b.as_array())
        .map(|arr| arr.iter().filter(|b| b.get("event").and_then(|e| e.as_str()) == Some(event)).collect())
        .unwrap_or_default();
    if behaviors.is_empty() {
        return;
    }
    let mut cs = render_ctx.clone();
    if let serde_json::Value::Object(root) = &mut cs {
        let mut ev = serde_json::json!({ "value": text });
        if let (Some(k), "keydown") = (key, event) {
            ev["key"] = serde_json::Value::String(k.to_string());
        }
        root.insert("event".into(), ev);
    }
    for b in behaviors.iter().filter(|b| behavior_condition_holds(b, &cs)) {
        if let Some(effects) = b.get("effects").and_then(|e| e.as_array()) {
            run_yaml_effects(effects, &cs, st);
        }
        if let Some(action) = b.get("action").and_then(|a| a.as_str()) {
            let empty = serde_json::Map::new();
            let decl = b.get("params").and_then(|p| p.as_object()).unwrap_or(&empty);
            let params = resolve_behavior_params(decl, &cs);
            let _ = dispatch_action(action, &params, st);
        }
    }
}

/// The live text of the DOM input with `id`: a key event carries no form
/// value, so the field is read where the user typed it. Empty off the web.
fn field_text(id: &str) -> String {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id(id))
            .and_then(|el| js_sys::Reflect::get(&el, &"value".into()).ok())
            .and_then(|v| v.as_string())
            .unwrap_or_default()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = id;
        String::new()
    }
}

/// Whether `el` declares a behavior for `event`.
fn declares_event(el: &serde_json::Value, event: &str) -> bool {
    el.get("behavior").and_then(|b| b.as_array())
        .is_some_and(|arr| arr.iter().any(|b| b.get("event").and_then(|e| e.as_str()) == Some(event)))
}

fn run_input_commit_behavior(
    el: &serde_json::Value,
    field: &str,
    committed: &serde_json::Value,
    render_ctx: &serde_json::Value,
    st: &mut crate::workspace::app_state::AppState,
) {
    run_input_behavior(el, field, committed, render_ctx, st, "commit");
}

/// Put a click's modifier state into `ctx`'s `event` object, KEEPING what the
/// render put there: a boolean kind's press carries `event.value`, the new
/// checked state, and its behavior reads it (the Gradient panel's dither
/// checkbox). This used to REPLACE `event`, so `event.value` read null at
/// click time.
fn merge_event_modifiers(ctx: &mut serde_json::Value, alt: bool, shift: bool, meta: bool, ctrl: bool) {
    let serde_json::Value::Object(obj) = ctx else { return };
    let ev = obj.entry("event".to_string()).or_insert_with(|| serde_json::json!({}));
    if !ev.is_object() {
        *ev = serde_json::json!({});
    }
    let e = ev.as_object_mut().expect("an object");
    for (k, v) in [("alt", alt), ("shift", shift), ("meta", meta), ("ctrl", ctrl)] {
        e.insert(k.to_string(), serde_json::Value::Bool(v));
    }
}

/// The context a boolean kind's press runs in: the render context with
/// `event.value` set to the NEW checked state (WIDGET_EVENTS.md: the declared
/// press behavior owns the write, and `event.value` is what it writes).
fn boolean_press_ctx(ctx: &serde_json::Value, checked: bool) -> serde_json::Value {
    let mut c = ctx.clone();
    if !c.is_object() {
        c = serde_json::json!({});
    }
    let obj = c.as_object_mut().expect("an object");
    let ev = obj.entry("event".to_string()).or_insert_with(|| serde_json::json!({}));
    if !ev.is_object() {
        *ev = serde_json::json!({});
    }
    ev.as_object_mut().expect("an object").insert("value".to_string(), serde_json::Value::Bool(!checked));
    c
}

/// Whether `el` is a boolean kind (`toggle`, `checkbox`), whose press runs the
/// behaviors declared under any of `PRESS_EVENTS`.
fn is_boolean_kind(el: &serde_json::Value) -> bool {
    el.get("type").and_then(|t| t.as_str())
        .is_some_and(|t| crate::interpreter::widget_commit::BOOLEAN_KINDS.contains(&t))
}

/// Whether `el` declares a behavior that a commit runs: `commit` or its synonym
/// `change` (`widget_commit::COMMIT_EVENTS`).
fn declares_commit_behavior(el: &serde_json::Value) -> bool {
    el.get("behavior").and_then(|b| b.as_array()).is_some_and(|arr| arr.iter().any(|b| {
        b.get("event").and_then(|e| e.as_str())
            .is_some_and(|e| crate::interpreter::widget_commit::COMMIT_EVENTS.contains(&e))
    }))
}

/// Run a text input's declared behavior for `event`, against a context in which
/// the widget's own bound field already holds the value being committed.
///
/// THE PATCHED CONTEXT IS THE POINT, and it is why this must not be replaced by
/// a bare `dispatch_action` at the call site. `layers.yaml` declares
///
/// ```text
/// behavior: [{ event: input, action: set_layers_search,
///              params: { query: "panel.search_query" } }]
/// ```
///
/// — SELF-REFERENTIAL: the parameter names the very field being edited. Evaluated
/// against the raw render context that expression yields the PREVIOUS value, so
/// the search would lag exactly one keystroke while every test that dispatches
/// the action directly still passed. Patching `panel.<field>` first is what makes
/// the declared spelling mean what it reads as.
///
/// Generalized from a commit-only, effects-only hook on 2026-07-30 (council
/// Q3.1). It handled `event: commit` and ran `effects` alone, so a widget
/// declaring `event: input` with an `action:` — which `lp_search_input` has
/// always declared — was simply never run, and both ports reached around the
/// declared route with native code instead.
fn run_input_behavior(
    el: &serde_json::Value,
    field: &str,
    committed: &serde_json::Value,
    render_ctx: &serde_json::Value,
    st: &mut crate::workspace::app_state::AppState,
    event: &str,
) {
    let behaviors: Vec<&serde_json::Value> = el
        .get("behavior")
        .and_then(|b| b.as_array())
        .map(|arr| {
            arr.iter()
                .filter(|b| {
                    let e = b.get("event").and_then(|e| e.as_str());
                    // A commit runs the behaviors declared under either
                    // synonym, `commit` or `change`, in declared order
                    // (`widget_commit::COMMIT_EVENTS`). The Gradient panel's
                    // value widgets declare `change`, and before 2026-11-06
                    // this hook ran none of them (web level 2, 6 scripts).
                    e == Some(event)
                        || (event == "commit" && e.is_some_and(|e|
                            crate::interpreter::widget_commit::COMMIT_EVENTS.contains(&e)))
                })
                .collect()
        })
        .unwrap_or_default();
    if behaviors.is_empty() {
        return;
    }
    let cs = patch_ctx_for_input(render_ctx, field, committed);
    for b in behaviors.iter().filter(|b| behavior_condition_holds(b, &cs)) {
        if let Some(effects) = b.get("effects").and_then(|e| e.as_array()) {
            run_yaml_effects(effects, &cs, st);
        }
        // ...and the ACTION half, which this hook never ran. Params are
        // evaluated against the patched context, so a self-referential param
        // resolves to the new value rather than the stale one.
        if let Some(action) = b.get("action").and_then(|a| a.as_str()) {
            let empty = serde_json::Map::new();
            let decl = b.get("params").and_then(|p| p.as_object()).unwrap_or(&empty);
            let params = resolve_behavior_params(decl, &cs);
            let _ = dispatch_action(action, &params, st);
        }
    }
}

/// Whether the Layers filter's item `value` is an action already IN FORCE
/// (WIDGET_EVENTS.md, "Showing an item's check"), by the shared rule
/// (`widget_commit::action_in_force`). This app holds the filter as a typed
/// set rather than in the panel scope, so the set is projected into
/// `panel.type_filter` first, sorted: a set has no order, and a list does.
/// An unknown answer shows no tick, as a toggle's unknown check does.
fn layers_filter_item_in_force(
    el: &serde_json::Value,
    value: &str,
    render_ctx: &serde_json::Value,
    st: &crate::workspace::app_state::AppState,
) -> bool {
    let Some(item) = el.get("items").and_then(|i| i.as_array()).into_iter().flatten()
        .find(|i| i.get("value").and_then(|v| v.as_str()) == Some(value))
    else {
        return false;
    };
    let Some(ws) = crate::interpreter::workspace::Workspace::load() else { return false };
    let mut filter: Vec<String> = st.layers_type_filter.iter().cloned().collect();
    filter.sort();
    let mut scope = render_ctx.clone();
    if !scope.is_object() {
        scope = serde_json::json!({});
    }
    let panel = scope.as_object_mut().expect("object").entry("panel").or_insert_with(|| serde_json::json!({}));
    if let serde_json::Value::Object(p) = panel {
        p.insert("type_filter".into(), serde_json::json!(filter));
    }
    crate::interpreter::widget_commit::action_in_force(item, "layers_panel_content", ws.actions(), &scope)
        == serde_json::Value::Bool(true)
}

/// Pick a dropdown item by its `value` (WIDGET_EVENTS.md, "Picking a
/// dropdown item"): `toggle`, or with Alt held `alt_toggle`. An `action` item
/// runs its own action; any other item runs every behavior declared for the
/// event, with `item` bound to the whole item and `event.value` to its value.
/// Returns false, and changes nothing, when no declared item has that value.
fn run_pick_behavior(
    el: &serde_json::Value,
    value: &str,
    alt: bool,
    render_ctx: &serde_json::Value,
    st: &mut crate::workspace::app_state::AppState,
) -> bool {
    let Some(item) = el.get("items").and_then(|i| i.as_array()).into_iter().flatten()
        .find(|i| i.is_object() && i.get("value").and_then(|v| v.as_str()) == Some(value))
    else {
        return false;
    };
    let mut cs = render_ctx.clone();
    if let serde_json::Value::Object(root) = &mut cs {
        root.insert("item".into(), item.clone());
        root.insert("event".into(), serde_json::json!({ "value": value, "alt": alt }));
    }
    let empty = serde_json::Map::new();
    if item.get("type").and_then(|t| t.as_str()) == Some("action") {
        if let Some(action) = item.get("action").and_then(|a| a.as_str()) {
            let decl = item.get("params").and_then(|p| p.as_object()).unwrap_or(&empty);
            let _ = dispatch_action(action, &resolve_behavior_params(decl, &cs), st);
        }
        return true;
    }
    let event = if alt { "alt_toggle" } else { "toggle" };
    for b in el.get("behavior").and_then(|b| b.as_array()).into_iter().flatten()
        .filter(|b| b.get("event").and_then(|e| e.as_str()) == Some(event))
    {
        if let Some(effects) = b.get("effects").and_then(|e| e.as_array()) {
            run_yaml_effects(effects, &cs, st);
        }
        if let Some(action) = b.get("action").and_then(|a| a.as_str()) {
            let decl = b.get("params").and_then(|p| p.as_object()).unwrap_or(&empty);
            let _ = dispatch_action(action, &resolve_behavior_params(decl, &cs), st);
        }
    }
    true
}

/// `run_yaml_effects` with the owning action's name threaded in (OP_LOG.md §9).
/// The batch owner stamps `name_txn(action)` just before `commit_txn` so every
/// menu/keyboard/panel-dispatched undoable transaction is named — closing the
/// `name=None` legibility hole for the primary action surface (not just the
/// tool-gesture dispatches). Re-entrant calls (foreach/branch bodies) pass
/// `None` so only the owner names, matching the effects.rs nested-call rule.
fn run_yaml_effects_named(
    effects: &[serde_json::Value],
    ctx_in: &serde_json::Value,
    st: &mut crate::workspace::app_state::AppState,
    action_name: Option<&str>,
) -> Vec<serde_json::Value> {
    run_yaml_effects_named_in_dialog(effects, ctx_in, st, action_name, None)
}

fn run_yaml_effects_named_in_dialog(
    effects: &[serde_json::Value],
    ctx_in: &serde_json::Value,
    st: &mut crate::workspace::app_state::AppState,
    action_name: Option<&str>,
    mut active_dialog: Option<&mut Option<super::dialog_state::DialogState>>,
) -> Vec<serde_json::Value> {
    // The batch's own copy, made by the first effect that binds a name in it.
    let mut scope = std::borrow::Cow::Borrowed(ctx_in);
    let mut deferred = Vec::new();
    // OP_LOG.md Increment 1, sub-step 6: a YAML action opens its undo
    // transaction via the `snapshot` effect; this loop owns it only if none was
    // open when it started (reentrancy-safe — foreach/branch bodies re-enter
    // run_yaml_effects, and doc.* effects delegate to effects.rs::run_effects
    // which has the same ownership rule). The owner commits once at the end so
    // the whole action is one undo step. commit_txn is a no-op if nothing opened.
    let owns_txn = st.tabs.get(st.active_tab).map_or(false, |t| !t.model.in_txn());
    // A transaction opened inside this batch by any bracket (`edit_document`,
    // `with_txn`, or a direct `begin_txn`) takes the action's name at
    // `begin_txn` (row 415). Track the tab's stable id so restoration always
    // targets the exact model we set it on even if an effect switches or
    // removes tabs.
    let batch_name_restore = if owns_txn {
        match (action_name, st.tabs.get_mut(st.active_tab)) {
            (Some(action), Some(t)) => {
                let prior = t.model.batch_action_name.replace(action.to_string());
                Some((t.id, prior))
            }
            _ => None,
        }
    } else {
        None
    };
    for eff in effects {
        deferred.extend(run_yaml_effect(
            eff,
            &mut scope,
            st,
            action_name,
            active_dialog.as_deref_mut(),
        ));
    }
    if owns_txn {
        if let Some(t) = st.tabs.get_mut(st.active_tab) {
            // Name every production transaction with its action verb before
            // committing (OP_LOG.md §9). `name_txn` is a no-op if nothing opened
            // a txn this batch, so a no-edit action stays anonymous.
            if let Some(action) = action_name {
                t.model.name_txn(action);
            }
            t.model.commit_txn();
        }
    }
    if let Some((tab_id, prior)) = batch_name_restore {
        if let Some(t) = st.tabs.iter_mut().find(|t| t.id == tab_id) {
            t.model.batch_action_name = prior;
        }
    }
    deferred
}

#[cfg(test)]
thread_local! {
    /// TEST ONLY: the keys [`report_unknown_effect`] named since the last
    /// [`take_unknown_effects`]. The app's word is a console warning, which a
    /// test cannot read.
    static UNKNOWN_EFFECTS: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// TEST ONLY: drain what this thread's runner has named unknown.
#[cfg(test)]
pub(crate) fn take_unknown_effects() -> Vec<String> {
    UNKNOWN_EFFECTS.with(|u| std::mem::take(&mut *u.borrow_mut()))
}

/// Name an effect key the web runner does not run (STATUS-jas row 381): the
/// reference's `{level: warning, key, reason: unknown_effect}`, as the `set:`
/// diagnostics are reported (a console warning on wasm, stderr off it).
fn report_unknown_effect(key: &str) {
    let d = super::schema::Diagnostic::warning(key, "unknown_effect");
    let msg = format!("[effect] {} key={:?} reason={}", d.level, d.key, d.reason);
    #[cfg(target_arch = "wasm32")]
    web_sys::console::warn_1(&msg.into());
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{msg}");
    #[cfg(test)]
    UNKNOWN_EFFECTS.with(|u| u.borrow_mut().push(d.key));
}

fn run_yaml_effect(
    eff: &serde_json::Value,
    eval_ctx: &mut std::borrow::Cow<'_, serde_json::Value>,
    st: &mut crate::workspace::app_state::AppState,
    // The enclosing action's verb, handed to a nested `foreach` or `if` body
    // so a transaction that opens INSIDE it is named with the action when the
    // body's batch commits it (row 327; `effects::run_one` the same).
    action_name: Option<&str>,
    mut active_dialog: Option<&mut Option<super::dialog_state::DialogState>>,
) -> Vec<serde_json::Value> {
    let mut deferred = Vec::new();

    // Extract optional `as: <name>` return-binding (PHASE3 §5.5). Effects
    // that return a value (doc.delete_at, doc.clone_at) store it in ctx
    // under this name; subsequent effects can reference it by identifier.
    let as_name: Option<String> = eff.get("as")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    // Bare-string effects: `- snapshot` → {snapshot: null}. Every bare verb
    // other than snapshot IS its one-key form (`- doc.revert` is
    // `{doc.revert: null}`, `- close_dialog` is `{close_dialog: null}`), so it
    // runs through the arms below, the ones written for it (row 376). Until
    // then this branch returned having done NOTHING for every other bare verb:
    // web Edit > Copy wrote no clipboard, and the orphan confirms' Delete and
    // Cut deleted nothing. The schema closes the set of bare verbs
    // (`schema/action.schema.json`).
    if let Some(name) = eff.as_str() {
        if name == "snapshot" {
            if let Some(tab) = st.tabs.get_mut(st.active_tab) {
                tab.model.begin_txn();
            }
            return deferred;
        }
        let mut one = serde_json::Map::new();
        one.insert(name.to_string(), serde_json::Value::Null);
        return run_yaml_effect(
            &serde_json::Value::Object(one),
            eval_ctx,
            st,
            action_name,
            active_dialog,
        );
    }

    // clear_dialog_snapshot (an OK action's, before its close_dialog): the
    // web's dialog is a signal (`dialog_view`) whose close never restores a
    // snapshot, so there is nothing to clear here and this does NOTHING, on
    // purpose. The arm is explicit so the silence is the web's, not an
    // unknown key's (row 376; the shared runner clears the store's).
    if eff.get("clear_dialog_snapshot").is_some() {
        return deferred;
    }

    // log: a message, and a no-op, as in the reference and Swift. Explicit so
    // the silence is the web's, not an unknown key's (row 381).
    if eff.get("log").is_some() {
        return deferred;
    }

    // increment / decrement of `tab_count`: the web DERIVES `tab_count` from
    // its tab list (`build_appstate_ctx`), so there is nothing to write. The
    // silence is for that key alone (row 381): any other key is named below.
    if ["increment", "decrement"].iter().any(|v| {
        eff.get(*v).and_then(|a| a.get("key")).and_then(|k| k.as_str()) == Some("tab_count")
    }) {
        return deferred;
    }

    // preferences.toggle_member: { key, value } — toggle `value` (an
    // expression) in the LIST preference at `key` (a literal dotted path), as a
    // user override: the shared runner's arm, which this runner never reached
    // (it hands the shared runner `doc.*` keys only), so the Brushes panel's
    // persistent-library toggle did nothing on the web until row 381.
    if let Some(args) = eff.get("preferences.toggle_member").and_then(|v| v.as_object()) {
        let key = args.get("key").and_then(|v| v.as_str()).unwrap_or("");
        let value = match args.get("value") {
            Some(serde_json::Value::String(e)) => super::effects::value_to_json(&super::expr::eval(e, &*eval_ctx)),
            Some(other) => other.clone(),
            None => serde_json::Value::Null,
        };
        if !key.is_empty() && !value.is_null() {
            super::preferences::toggle_member(key, &value);
        }
        return deferred;
    }

    // let: { name: expr, ... } — PHASE3 §5.1
    if let Some(bindings) = eff.get("let").and_then(|v| v.as_object()) {
        for (name, expr_v) in bindings {
            let val_json = if let Some(expr_str) = expr_v.as_str() {
                let val = super::expr::eval(expr_str, &*eval_ctx);
                super::effects::value_to_json(&val)
            } else {
                expr_v.clone()
            };
            if let Some(map) = eval_ctx.to_mut().as_object_mut() {
                map.insert(name.clone(), val_json);
            }
        }
        return deferred;
    }

    // layout: {op: <verb>, <field>: <expr>, ...} — one verb of the shared
    // layout-op runtime (`layout_apply`), the one the workspace_operations
    // corpus pins. `op` is the literal verb; every other string is an
    // expression (`kind: param.pane`). The window verbs (toggle_pane, ...)
    // name what the panes do through it.
    if let Some(spec) = eff.get("layout").and_then(|v| v.as_object()) {
        let mut op = serde_json::Map::new();
        for (k, v) in spec {
            let val = match v.as_str() {
                Some(e) if k != "op" => super::effects::value_to_json(&super::expr::eval(e, &*eval_ctx)),
                _ => v.clone(),
            };
            op.insert(k.clone(), val);
        }
        crate::workspace::layout_apply::layout_apply(&mut st.workspace_layout, &serde_json::Value::Object(op));
        return deferred;
    }

    // snapshot — PHASE3 §5.2
    if eff.get("snapshot").is_some() {
        if let Some(tab) = st.tabs.get_mut(st.active_tab) {
            tab.model.begin_txn();
        }
        return deferred;
    }

    // reset_paragraph_panel — Phase 4. Restores defaults across all
    // Paragraph panel controls and removes the corresponding paragraph
    // attrs from every wrapper tspan in the selection (identity rule).
    if eff.get("reset_paragraph_panel").is_some() {
        st.reset_paragraph_panel();
        return deferred;
    }

    // reset_align_panel — Phase 2 Align implementation. Restores
    // defaults across the four AlignPanelState fields (the panel is
    // otherwise stateless — no selection-apply step needed).
    if eff.get("reset_align_panel").is_some() {
        st.reset_align_panel();
        return deferred;
    }

    // Align panel operations — Phase 2 Align implementation. Each of
    // the 14 Align / Distribute / Distribute Spacing buttons fires a
    // same-named platform effect; the handler builds an
    // AlignReference from panel state and applies the algorithm's
    // translations to the selection. See ALIGN.md and
    // algorithms/align.rs.
    for &op in &[
        "align_left", "align_horizontal_center", "align_right",
        "align_top", "align_vertical_center", "align_bottom",
        "distribute_left", "distribute_horizontal_center", "distribute_right",
        "distribute_top", "distribute_vertical_center", "distribute_bottom",
        "distribute_vertical_spacing", "distribute_horizontal_spacing",
    ] {
        if eff.get(op).is_some() {
            st.apply_align_operation(op);
            return deferred;
        }
    }

    // Boolean panel — compound-shape menu actions. See BOOLEAN.md
    // §Panel actions.
    if eff.get("make_compound_shape").is_some() {
        st.apply_make_compound_shape();
        return deferred;
    }
    if eff.get("release_compound_shape").is_some() {
        st.apply_release_compound_shape();
        return deferred;
    }
    if eff.get("release_transform").is_some() {
        st.apply_release_transform();
        return deferred;
    }
    if eff.get("expand_compound_shape").is_some() {
        st.apply_expand_compound_shape();
        return deferred;
    }

    // Boolean panel — destructive operations. All nine are wired.
    for &op in &[
        "union", "subtract_front", "intersection", "exclude",
        "divide", "trim", "merge", "crop", "subtract_back",
    ] {
        let key = format!("boolean_{op}");
        if eff.get(&key).is_some() {
            st.apply_boolean_operation(op);
            return deferred;
        }
    }

    // Boolean panel — compound-creating variants (Alt+click on the
    // four Shape Mode buttons).
    for &op in &["union", "subtract_front", "intersection", "exclude"] {
        let key = format!("boolean_{op}_compound");
        if eff.get(&key).is_some() {
            st.apply_compound_creation(op);
            return deferred;
        }
    }

    // Boolean panel — Repeat Boolean Operation. Reads
    // boolean_panel.last_op (populated by every destructive and
    // compound-creating action) and re-dispatches. No-op when
    // last_op is None.
    if eff.get("repeat_boolean_operation").is_some() {
        st.apply_repeat_boolean_operation();
        return deferred;
    }

    // Boolean panel — Reset Panel. Clears last_op (makes Repeat a
    // no-op until the next op click). Boolean Options values are
    // left alone; the dialog's own Defaults button resets those.
    if eff.get("reset_boolean_panel").is_some() {
        st.reset_boolean_panel();
        return deferred;
    }

    // toggle_paragraph_field: <field_name> — Phase 4. Flips the named
    // bool on the typed paragraph panel state, then re-applies. Used by
    // toggle_hanging_punctuation. Syncs from selection first so other
    // panel fields don't overwrite the wrapper with stale defaults.
    if let Some(name) = eff.get("toggle_paragraph_field").and_then(|v| v.as_str()) {
        st.sync_paragraph_panel_from_selection();
        let pp = &mut st.paragraph_panel;
        let cur = match name {
            "hyphenate" => pp.hyphenate,
            "hanging_punctuation" => pp.hanging_punctuation,
            _ => return deferred,
        };
        set_paragraph_field(pp, name, &serde_json::json!(!cur));
        st.apply_paragraph_panel_to_selection();
        return deferred;
    }


    // foreach: { source, as } do: [...] — PHASE3 §5.3
    if let Some(spec) = eff.get("foreach").and_then(|v| v.as_object()) {
        let source_expr = spec.get("source").and_then(|v| v.as_str()).unwrap_or("");
        let var_name = spec.get("as").and_then(|v| v.as_str()).unwrap_or("item");
        let body = eff.get("do")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        // Evaluate source in current scope
        let items_val = super::expr::eval(source_expr, &*eval_ctx);
        let items = match items_val {
            super::expr_types::Value::List(arr) => arr,
            _ => return deferred,
        };
        // One iteration scope, inheriting from the outer: the body binds its own
        // names in a copy, so an item's are gone for the next.
        let mut iter_ctx = serde_json::Value::clone(eval_ctx);
        for (i, item) in items.into_iter().enumerate() {
            if let Some(m) = iter_ctx.as_object_mut() {
                m.insert(var_name.to_string(), item);
                m.insert("_index".to_string(), serde_json::json!(i));
            }
            deferred.extend(run_yaml_effects_named_in_dialog(
                &body, &iter_ctx, st, action_name, active_dialog.as_deref_mut(),
            ));
        }
        return deferred;
    }

    // ── Artboard effects (ARTBOARDS.md) ─────────────────────────
    //
    // The seven `doc.*` artboard keys live in `artboard_effects` (W2b-14),
    // web-free, so the engine hosts them too. They reach it through the
    // `doc.*` fallback at the end of this function.

    // geometry.export_pdf: { filename_hint }  — PRINT.md §1B.
    // Generates a PDF from the active document and triggers a browser
    // blob download. filename_hint is the suggested download name; if
    // unset or empty, derives one from the tab's filename via
    // pdf_filename_for_tab.
    if let Some(spec) = eff.get("geometry.export_pdf").and_then(|v| v.as_object()) {
        let Some(tab) = st.tabs.get(st.active_tab) else { return deferred; };
        let hint = spec
            .get("filename_hint")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| pdf_filename_for_tab(&tab.model.filename));
        crate::workspace::clipboard::export_pdf(tab.model.document(), &st.brush_libraries, hint);
        return deferred;
    }

    // The eight print-config field setters (PRINT.md §1–§6) — OP_LOG.md §9
    // Phase P1. Each evaluates its YAML `value` expr to a RESOLVED literal,
    // builds a `{op, field, value[, index]}` op JSON, and routes through the
    // SHARED `op_apply` dispatcher (which calls `apply_print_config_field`, the
    // same field-match + type-coerce + `edit_document` body the renderer used
    // inline before P1). Routing through `op_apply` JOURNALS the edit as a real
    // op so it replays byte-identically (the checkpoint_equivalence gate) and is
    // legible to capture/recipe/AI surfaces — the production proving ground for
    // the actions.yaml↔op_apply unification. `set_output_ink_field` also carries
    // an `index`; the others ignore it. The transaction is already owned/named/
    // committed by `run_yaml_effects_named` (the action emits `snapshot` first),
    // so the per-verb work is just: resolve → op JSON → op_apply.
    {
        // The op is built by `effects::print_field_op`, the one builder the
        // engine's runner calls too (flask STATUS §270: the engine refused
        // Document Setup's OK until it shared this).
        for (yaml_key, _) in super::effects::PRINT_FIELD_EFFECTS {
            if let Some(spec) = eff.get(*yaml_key).filter(|v| v.is_object()) {
                let op = super::effects::print_field_op(yaml_key, spec, &|e| super::expr::eval(e, &*eval_ctx));
                if let (Some(op), Some(tab)) = (op, st.tabs.get_mut(st.active_tab)) {
                    let _ = crate::document::op_apply::op_apply(&mut tab.model, &op);
                }
                return deferred;
            }
        }
    }

    // The Layers panel's structural verbs (`doc.create_layer`, `doc.insert_at`,
    // `doc.delete_at`, `doc.clone_at`, `doc.insert_after`, `doc.unpack_group_at`,
    // `doc.wrap_in_layer`, `doc.wrap_in_group`, `doc.set`): ONE implementation,
    // `layer_doc_effects`, which the shared runner the engine runs calls too. An
    // `as:` name binds the verb's return value (computed before it mutates) in
    // this runner's ctx for the effects after it.
    if let Some((name, spec)) = eff.as_object().and_then(|m| m.iter()
        .find(|(k, _)| super::layer_doc_effects::VERBS.contains(&k.as_str())))
    {
        let (name, spec) = (name.clone(), spec.clone());
        let scope: &serde_json::Value = eval_ctx;
        let eval = |e: &str| super::expr::eval(e, scope);
        if let Some(tab) = st.tabs.get_mut(st.active_tab) {
            let bound = as_name.as_ref()
                .and_then(|_| super::layer_doc_effects::binding(&name, &spec, &eval, &tab.model));
            super::layer_doc_effects::run(&name, &spec, scope, &eval, &mut tab.model);
            if let (Some(as_n), Some(v)) = (as_name, bound) {
                if let Some(map) = eval_ctx.to_mut().as_object_mut() {
                    map.insert(as_n, v);
                }
            }
        }
        return deferred;
    }

    // doc.new_symbol: Make Symbol, `symbols_host::run_new_symbol` (the
    // engine's runner calls it too); `as:` binds the master it made, which
    // exists only after the op, in this runner's ctx.
    if eff.get("doc.new_symbol").is_some() {
        if let Some(tab) = st.tabs.get_mut(st.active_tab) {
            let master = super::symbols_host::run_new_symbol(&mut tab.model);
            if let Some(as_n) = as_name && let Some(map) = eval_ctx.to_mut().as_object_mut() {
                map.insert(as_n, master.map_or(serde_json::Value::Null, serde_json::Value::String));
            }
        }
        return deferred;
    }

    // doc.copy_selection_to_clipboard — copy the current selection to the
    // SYSTEM clipboard as SVG (cut OK path). Mirrors the inline copy the
    // menu/keyboard cut runs. This is a non-document side effect (no snapshot
    // needed), so the cut_orphan OK action lists exactly one `snapshot` before
    // the document-mutating doc.delete_selection. The selection is preserved
    // across opening the confirm dialog, so this copies exactly what the user
    // was about to cut.
    //
    // It used to ALSO snapshot the selected elements into `tab.clipboard`; that
    // internal buffer is gone (D4/D5, ratified 2026-07-28 — see `TabState`), so
    // this site now writes the same one clipboard Swift's `copySelection` does.
    if eff.get("doc.copy_selection_to_clipboard").is_some() {
        if let Some(svg) = crate::workspace::clipboard::selection_to_svg(st) {
            crate::workspace::clipboard::clipboard_write(svg);
        }
        return deferred;
    }

    // app.close_window / app.save_all_then_close (row 374): the window
    // requests a native host carries out. The browser app has no window of its
    // own to close and saves no file, so here each does NOTHING, on purpose
    // (actions.yaml, `close_window` and `save_all_then_close`); the arm is
    // explicit so the silence is the spec's, not an unknown key's.
    if eff.get("app.close_window").is_some() || eff.get("app.save_all_then_close").is_some() {
        return deferred;
    }

    // doc.revert (row 374): File > Revert, the effects' one law
    // (`effects::revert_document`) over the bytes the tab was last opened from
    // or saved as (`TabState::saved_svg`). The browser's confirm is the menu's,
    // before it dispatches the action; the action itself never asks.
    if eff.get("doc.revert").is_some() {
        crate::workspace::clipboard::apply_revert(st);
        return deferred;
    }

    // doc.delete_selection is the shared runner's (`effects::run_doc_effect`),
    // reached through the `doc.*` fallback below, so the engine runs it too.

    // if: { condition, then, else }
    if let Some(cond) = eff.get("if").and_then(|v| v.as_object()) {
        let condition = cond.get("condition").and_then(|v| v.as_str()).unwrap_or("false");
        let result = super::expr::eval(condition, &*eval_ctx);
        let branch = if result.to_bool() { "then" } else { "else" };
        if let Some(serde_json::Value::Array(branch_effs)) = cond.get(branch) {
            // Nested list: own scope, doesn't leak back. A transaction that
            // opens in the branch is named with the action (row 327).
            deferred.extend(run_yaml_effects_named_in_dialog(
                branch_effs, eval_ctx, st, action_name, active_dialog.as_deref_mut(),
            ));
            if let Some(dlg_slot) = active_dialog.as_deref() {
                sync_dialog_into_ctx(eval_ctx.to_mut(), dlg_slot.as_ref(), st);
            }
        }
        return deferred;
    }

    // dispatch: <action_name> | { action: <name>, params: { ... } }
    // Generic indirection so YAML widgets can fire actions through
    // the dispatch_action pipeline. The Align panel uses this for
    // every align / distribute button click.
    if let Some(disp) = eff.get("dispatch") {
        let (action_name, params) = match disp {
            serde_json::Value::String(s) => (s.clone(), serde_json::Map::new()),
            serde_json::Value::Object(m) => {
                let name = m.get("action").and_then(|v| v.as_str())
                    .unwrap_or("").to_string();
                let raw_params = m.get("params").and_then(|p| p.as_object())
                    .cloned().unwrap_or_default();
                let resolved = resolve_dispatch_params(&raw_params, eval_ctx);
                (name, resolved)
            }
            _ => return deferred,
        };
        if !action_name.is_empty() {
            deferred.extend(dispatch_action_in_dialog(
                &action_name, &params, None, active_dialog.as_deref_mut(), st,
            ));
            if let Some(dlg_slot) = active_dialog.as_deref() {
                sync_dialog_into_ctx(eval_ctx.to_mut(), dlg_slot.as_ref(), st);
            }
        }
        return deferred;
    }

    // set: { key: expr_or_literal, ... }
    if let Some(set_map) = eff.get("set").and_then(|v| v.as_object()) {
        let mut evaluated = serde_json::Map::new();
        for (k, v) in set_map {
            let val = if let Some(expr_str) = v.as_str() {
                super::effects::value_to_json(&super::expr::eval(expr_str, eval_ctx))
            } else {
                v.clone()
            };
            evaluated.insert(k.clone(), val);
        }
        apply_set_effects(&evaluated, st);
        return deferred;
    }

    // select: { target, list, scope, scope_value, mode } — generic
    // list-selection effect for swatch / brush / row tile-style
    // panels. Plain click replaces the list with [target] and sets
    // the scope; mode "auto" reads event.shift / event.ctrl /
    // event.meta from the click ctx for shift-extend / ctrl-toggle
    // behaviors. The scope changes (panel.scope_field) reset the
    // selection when the user clicks into a different scope.
    if let Some(spec) = eff.get("select").and_then(|v| v.as_object()) {
        // A Brushes tile selects in the Brushes panel's generic state, by the
        // shared runner's `select` (which the engine also hosts).
        if spec.get("list").and_then(|v| v.as_str()) == Some("selected_brushes") {
            run_in_brushes_store(eff, eval_ctx, st, active_dialog.as_deref().and_then(|d| d.as_ref()));
        } else {
            apply_select_effect(spec, eval_ctx, st);
        }
        return deferred;
    }

    // An effect's `state.<key>` is the SELECTION-AWARE value the action ctx
    // carries (`build_appstate_ctx`), exactly what a `set` expression reads;
    // the app-state field is the fallback for a ctx without the key.
    let read_state = |key: &str, st: &crate::workspace::app_state::AppState| {
        eval_ctx.get("state").and_then(|s| s.get(key)).cloned()
            .unwrap_or_else(|| get_app_state_field(key, st))
    };

    // toggle: key -- flip a boolean app-state field (`{{...}}` interpolated,
    // as the reference does).
    if let Some(key) = eff.get("toggle").and_then(|v| v.as_str()) {
        let key = if key.contains("{{") { super::expr::eval_text(key, eval_ctx) } else { key.to_string() };
        let cur = read_state(&key, st).as_bool().unwrap_or(false);
        set_app_state_field(&key, &serde_json::Value::Bool(!cur), st);
        return deferred;
    }

    // swap: [key_a, key_b]
    if let Some(serde_json::Value::Array(keys)) = eff.get("swap") {
        if keys.len() == 2 {
            let a = keys[0].as_str().unwrap_or("").to_string();
            let b = keys[1].as_str().unwrap_or("").to_string();
            let a_val = read_state(&a, st);
            let b_val = read_state(&b, st);
            set_app_state_field(&a, &b_val, st);
            set_app_state_field(&b, &a_val, st);
        }
        return deferred;
    }

    // pop: panel.field_name
    if let Some(target) = eff.get("pop").and_then(|v| v.as_str()) {
        if target == "panel.isolation_stack" {
            if let Some(s) = st.isolation_stack_mut() { s.pop(); }
        }
        return deferred;
    }

    // list_toggle: { target, value, panel? } — set membership. The Layers type
    // filter is held as a typed set. Any other `panel.<key>` target is the list
    // in the effect's named `panel` (the Layers twirl's collapsed_paths), else
    // in the panel whose menu is running (`AppState::menu_panel`), written
    // through the panel-named `set_panel_state` route (the Brushes menu's Show
    // <Type> Brushes). With neither it is a no-op, as an unknown `list_push`
    // target is.
    if let Some(lt) = eff.get("list_toggle").and_then(|v| v.as_object()) {
        let target = lt.get("target").and_then(|v| v.as_str()).unwrap_or("");
        let value_expr = lt.get("value").and_then(|v| v.as_str()).unwrap_or("null");
        let value = super::effects::value_to_json(&super::expr::eval(value_expr, eval_ctx));
        if target == "panel.type_filter" {
            if let Some(t) = value.as_str() {
                if !st.layers_type_filter.remove(t) {
                    st.layers_type_filter.insert(t.to_string());
                }
            }
        } else if let (Some(key), Some(pid)) = (
            target.strip_prefix("panel."),
            lt.get("panel")
                .and_then(|v| v.as_str())
                .map(crate::panels::panel_menu::panel_content_id)
                .or_else(|| st.menu_panel.clone()),
        ) {
            let current = crate::panels::panel_menu::panel_menu_ctx(&pid, st)["panel"][key].clone();
            let mut list = current.as_array().cloned().unwrap_or_default();
            super::state_store::toggle_member(&mut list, value,
                                              lt.get("key").and_then(|v| v.as_str()),
                                              lt.get("insert").and_then(|v| v.as_object()));
            let mut sps = serde_json::Map::new();
            sps.insert("panel".into(), serde_json::Value::String(pid));
            sps.insert("key".into(), serde_json::Value::String(key.to_string()));
            sps.insert("value".into(), serde_json::Value::Array(list));
            apply_set_panel_state_with_ctx(&sps, st, None);
        }
        return deferred;
    }

    // list_push: { target, value, unique, max_length }
    if let Some(lp) = eff.get("list_push").and_then(|v| v.as_object()) {
        let target = lp.get("target").and_then(|v| v.as_str()).unwrap_or("");
        if target == "active_document.recent_colors" {
            let value_expr = lp.get("value").and_then(|v| v.as_str()).unwrap_or("null");
            let val = super::expr::eval(value_expr, eval_ctx);
            // Accept both Value::Color (e.g. from a `Color`-typed
            // bind) and Value::Str (already-stringified hex). The
            // recent_colors list is a Vec<String>.
            let hex_opt = match val {
                super::expr_types::Value::Str(s) => Some(s),
                super::expr_types::Value::Color(s) => Some(s),
                _ => None,
            };
            if let Some(hex) = hex_opt {
                let unique = lp.get("unique").and_then(|v| v.as_bool()).unwrap_or(false);
                let max_len = lp.get("max_length").and_then(|v| v.as_u64()).map(|n| n as usize);
                if let Some(tab) = st.tabs.get_mut(st.active_tab) {
                    tab.model.push_recent_color(hex, unique, max_len);
                }
            }
        } else if target == "panel.isolation_stack" {
            // Push a Path value onto the layers isolation stack.
            let value_expr = lp.get("value").and_then(|v| v.as_str()).unwrap_or("null");
            let val = super::expr::eval(value_expr, eval_ctx);
            if let super::expr_types::Value::Path(indices) = val {
                // Row 211: only a container (`Model::push_isolation_level`).
                if let Some(tab) = st.tabs.get_mut(st.active_tab) { tab.model.push_isolation_level(indices); }
            }
        }
        return deferred;
    }

    // set_panel_state: { key, value, panel? }
    if let Some(sps) = eff.get("set_panel_state").and_then(|v| v.as_object()) {
        apply_set_panel_state_with_ctx(sps, st, Some(&*eval_ctx));
        return deferred;
    }

    // swap_panel_state: [key_a, key_b]
    if let Some(serde_json::Value::Array(keys)) = eff.get("swap_panel_state") {
        if keys.len() == 2 {
            let a = keys[0].as_str().unwrap_or("");
            let b = keys[1].as_str().unwrap_or("");
            let sp = &mut st.stroke_panel;
            let a_val = get_stroke_field(sp, a);
            let b_val = get_stroke_field(sp, b);
            set_stroke_field(sp, a, &b_val);
            set_stroke_field(sp, b, &a_val);
        }
        return deferred;
    }

    // swap_panel_state: { panel: stroke, keys: [a, b] } — a no-op HERE, on
    // purpose. The web's Stroke panel IS the typed slot the global `stroke_*`
    // keys write, and `swap_arrowheads` swaps those too, in the same batch:
    // running this form as well swapped the slot back, and the button did
    // nothing (2026-10-25; `the_stroke_swap_button_trades_start_and_end_once_
    // on_the_typed_slot`). Explicit so the silence is the web's, not an unknown
    // key's (row 381); another panel's is named below.
    if eff.get("swap_panel_state").and_then(|s| s.get("panel")).and_then(|p| p.as_str()) == Some("stroke") {
        return deferred;
    }

    // open_dialog / close_dialog — apply live when a dialog stack is threaded
    // in (so a mid-batch close_dialog pops back to the parent dialog before a
    // following brush.options_confirm reads it), else defer for handling
    // outside the AppState borrow.
    let hands_back_a_dialog = eff.get("open_dialog").is_some() || eff.get("close_dialog").is_some();
    if hands_back_a_dialog {
        let mut resolved = eff.clone();
        if let Some(od) = eff.get("open_dialog").and_then(|o| o.as_object()) {
            if let Some(eff_params) = od.get("params").and_then(|p| p.as_object()) {
                let mut rp = serde_json::Map::new();
                for (k, v) in eff_params {
                    let val = if let Some(s) = v.as_str() {
                        super::effects::value_to_json(&super::expr::eval(s, eval_ctx))
                    } else { v.clone() };
                    rp.insert(k.clone(), val);
                }
                let mut new_od = od.clone();
                new_od.insert("params".to_string(), serde_json::Value::Object(rp));
                resolved = serde_json::json!({"open_dialog": new_od});
            }
            // `result_to` names a field of the dialog open NOW, so it is
            // resolved here, in the opener's scope (a nested dialog).
            if let Some(rt) = od.get("result_to").and_then(|r| r.as_str()) {
                resolved["open_dialog"]["result_to"] =
                    super::effects::value_to_json(&super::expr::eval(rt, eval_ctx));
            }
        }
        // `close_dialog: {result: <expr>}`: the result is evaluated here, in
        // the closing dialog's scope, and written into its parent on close.
        if let Some(r) = eff.get("close_dialog").and_then(|c| c.get("result")).and_then(|r| r.as_str()) {
            resolved = serde_json::json!({"close_dialog": {
                "result": super::effects::value_to_json(&super::expr::eval(r, eval_ctx))}});
        }
        if let Some(dlg_slot) = active_dialog.as_deref_mut() {
            apply_deferred_dialog_effects_to(std::slice::from_ref(&resolved), st, dlg_slot);
            sync_dialog_into_ctx(eval_ctx.to_mut(), dlg_slot.as_ref(), st);
        } else {
            deferred.push(resolved);
        }
        return deferred;
    }

    // Brush-library edits (BRUSH_LIBRARY_UNDO.md) and Brush Options OK
    // (`brush.options_confirm`, carrying the open dialog scope) run in the
    // shared runner. `open_menu` records a HOST request (`pending_menu`),
    // carried out of the shared runner the same way.
    const BRUSH_LIBRARY_KEYS: [&str; 7] = [
        "brush.delete_selected", "brush.duplicate_selected", "brush.sort_by_name", "brush.select_unused",
        "brush.save_library", "brush.options_confirm", "open_menu",
    ];
    if eff.as_object().is_some_and(|m| m.keys().any(|k| BRUSH_LIBRARY_KEYS.contains(&k.as_str()))) {
        run_in_brushes_store(eff, eval_ctx, st, active_dialog.as_deref().and_then(|d| d.as_ref()));
        return deferred;
    }

    // Save Gradient Library runs in the shared runner over the app-global
    // gradient tier and the Gradient panel's active library (design
    // 2026-11-17 §2).
    if eff.get("gradient.save_library").is_some() {
        run_in_gradients_store(eff, eval_ctx, st);
        return deferred;
    }

    // Swatch-library edits run in the shared runner, over the app-global
    // libraries and the Swatches panel's selection.
    if eff.as_object().is_some_and(|m| m.keys().any(|k| k.starts_with("swatch."))) {
        run_in_swatches_store(eff, eval_ctx, st);
        return deferred;
    }

    // Fallback: route Model-level `doc.*` effects (doc.zoom.*,
    // doc.pan.*, doc.translate_selection, doc.add_element, etc.) to
    // the effects.rs dispatcher so view actions like
    // fit_active_artboard / zoom_to_actual_size — which are dispatched
    // from the menubar / shortcuts via dispatch_action and end up
    // here, NOT via a tool's on_event — actually move the canvas. The
    // AppState-level doc.* mutations above (create_artboard,
    // wrap_in_group, …) have already returned by this point, so any
    // unhandled `doc.*` key is by definition Model-level.
    let has_unhandled_doc_effect = eff
        .as_object()
        .map(|m| m.keys().any(|k| k.starts_with("doc.")))
        .unwrap_or(false);
    if has_unhandled_doc_effect {
        if let Some(tab) = st.tabs.get_mut(st.active_tab) {
            let mut store = super::state_store::StateStore::new();
            let report = super::effects::run_effects(
                std::slice::from_ref(eff),
                &*eval_ctx,
                &mut store,
                Some(&mut tab.model),
                None,
                None,
                // OP_LOG.md §9: deliberately NOT named here — this is the
                // renderer.rs throwaway-StateStore delegation path (view
                // actions: fit_active_artboard, zoom_to_actual_size, …), not
                // the real tool on_event dispatch. Naming is wired at the
                // yaml_tool dispatch site instead.
                None,
            );
            // The shared runner's word on a key it has no arm for is the
            // web's word (row 381): until then this report was dropped.
            use super::effects::Unhandled;
            for u in &report.unhandled {
                if let Unhandled::UnknownEffect(key) | Unhandled::UnknownDocEffect(key) = u {
                    report_unknown_effect(key);
                }
            }
        }
        return deferred;
    }

    // No arm above ran this effect (STATUS-jas row 381): NAME it, as the
    // reference and Swift do, instead of returning having done nothing. A
    // dialog request is not unknown: it is handed back for the caller to run.
    // `as:` rides beside a verb and is not one.
    if !hands_back_a_dialog {
        if let Some(m) = eff.as_object() {
            for key in m.keys().filter(|k| k.as_str() != "as") {
                report_unknown_effect(key);
            }
        }
    }
    deferred
}

/// Run one effect in the shared runner on a `StateStore` that holds this app's
/// brush libraries, the Brushes panel's generic `panel_state`, and (when a
/// dialog is open) the active dialog's state/params, then carry the libraries
/// and panel state back. This app keeps the libraries in `st.brush_libraries`,
/// the panel in `panel_state`, and the open dialog outside `AppState`, so all
/// three are carried in around the run. Until 2026-09-26 the `brush.*` library
/// edits and the Brushes tile `select` were dropped in this app
/// (BRUSH_LIBRARY_UNDO.md); `brush.options_confirm` was wired here once the
/// dialog scope was carried in.
fn run_in_brushes_store(
    eff: &serde_json::Value,
    eval_ctx: &serde_json::Value,
    st: &mut crate::workspace::app_state::AppState,
    dialog: Option<&super::dialog_state::DialogState>,
) {
    const BRUSHES: &str = "brushes_panel_content";
    let mut store = super::state_store::StateStore::new();
    store.set_data_path("brush_libraries", st.brush_libraries.clone());
    let scope: std::collections::HashMap<String, serde_json::Value> = st.panel_state
        .get(BRUSHES).map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();
    store.init_panel(BRUSHES, scope);
    // The shared `select` writes the ACTIVE panel.
    store.set_active_panel(Some(BRUSHES));
    if let Some(ds) = dialog {
        store.init_dialog_with_props(
            &ds.id,
            ds.state.clone(),
            Some(ds.params.clone()),
            ds.props.clone(),
        );
    }
    let model = st.tabs.get_mut(st.active_tab).map(|t| &mut t.model);
    super::effects::run_effects(std::slice::from_ref(eff), eval_ctx, &mut store, model, None, None, None);
    st.brush_libraries = store.get_data_path("brush_libraries");
    // The host queues the run filled: a save's file write, and a menu the
    // button asked the host to pop up. Appended / latest-wins, as the store's.
    st.pending_writes.append(&mut store.pending_writes);
    if let Some(menu) = store.pending_menu.take() {
        st.pending_menu = Some(menu);
    }
    if let Some(out) = store.panel_scope(BRUSHES) {
        let entry = st.panel_state.entry(BRUSHES.to_string()).or_default();
        for (k, v) in out {
            entry.insert(k.clone(), v.clone());
        }
    }
}

/// Run one `swatch.*` effect in a store seeded with the app-global swatch
/// libraries and the Swatches panel's `selected_library` and
/// `selected_swatches`, then write the libraries and the selection back. The
/// brush-library twin is [`run_in_brushes_store`]; the web keeps the Swatches
/// panel's state in its typed `swatches_panel`, so the two keys are carried
/// across by name.
fn run_in_swatches_store(
    eff: &serde_json::Value,
    eval_ctx: &serde_json::Value,
    st: &mut crate::workspace::app_state::AppState,
) {
    const SWATCHES: &str = "swatches_panel_content";
    let mut store = super::state_store::StateStore::new();
    store.set_data_path("swatch_libraries", st.swatch_libraries.clone());
    let scope: std::collections::HashMap<String, serde_json::Value> = [
        ("selected_library".to_string(), serde_json::json!(st.swatches_panel.selected_library)),
        ("selected_swatches".to_string(), serde_json::json!(st.swatches_panel.selected_swatches)),
        ("open_libraries".to_string(), st.swatches_panel.open_libraries.clone()),
    ].into();
    store.init_panel(SWATCHES, scope);
    store.set_active_panel(Some(SWATCHES));
    let model = st.tabs.get_mut(st.active_tab).map(|t| &mut t.model);
    super::effects::run_effects(std::slice::from_ref(eff), eval_ctx, &mut store, model, None, None, None);
    st.swatch_libraries = store.get_data_path("swatch_libraries");
    if let Some(sel) = store.get_panel(SWATCHES, "selected_swatches").as_array() {
        st.swatches_panel.selected_swatches = sel.iter().filter_map(|v| v.as_i64()).collect();
    }
    // `swatch.save_library` opens and selects a new library and queues its
    // file write (design §3.4), carried out as the brush runner's are.
    if let Some(lib) = store.get_panel(SWATCHES, "selected_library").as_str() {
        st.swatches_panel.selected_library = lib.to_string();
    }
    let open = store.get_panel(SWATCHES, "open_libraries");
    if open.is_array() {
        st.swatches_panel.open_libraries = open.clone();
    }
    st.pending_writes.append(&mut store.pending_writes);
}

/// Run one effect in the shared runner on a `StateStore` that holds this app's
/// gradient libraries (`AppState::gradient_libraries`) and the Gradient
/// panel's generic state, then carry the libraries, the panel state and any
/// queued file write back. `run_in_swatches_store` is the twin.
fn run_in_gradients_store(
    eff: &serde_json::Value,
    eval_ctx: &serde_json::Value,
    st: &mut crate::workspace::app_state::AppState,
) {
    const GRADIENT: &str = "gradient_panel_content";
    let mut store = super::state_store::StateStore::new();
    store.set_data_path("gradient_libraries", st.gradient_libraries.clone());
    let mut scope: std::collections::HashMap<String, serde_json::Value> = crate::interpreter::workspace::Workspace::load()
        .map(|ws| ws.panel_state_defaults(GRADIENT).into_iter().collect()).unwrap_or_default();
    if let Some(stored) = st.panel_state.get(GRADIENT) {
        for (k, v) in stored { scope.insert(k.clone(), v.clone()); }
    }
    store.init_panel(GRADIENT, scope);
    store.set_active_panel(Some(GRADIENT));
    let model = st.tabs.get_mut(st.active_tab).map(|t| &mut t.model);
    super::effects::run_effects(std::slice::from_ref(eff), eval_ctx, &mut store, model, None, None, None);
    st.gradient_libraries = store.get_data_path("gradient_libraries");
    if let Some(out) = store.panel_scope(GRADIENT) {
        let entry = st.panel_state.entry(GRADIENT.to_string()).or_default();
        for (k, v) in out { entry.insert(k.clone(), v.clone()); }
    }
    st.pending_writes.append(&mut store.pending_writes);
}

// ── Artboards panel-state setter (ARTBOARDS.md) ─────────────────────────
//
// Routes `set_panel_state { panel: artboards, key, value }` to the matching
// AppState field. Five keys mirror workspace/panels/artboards.yaml's state
// block: artboards_panel_selection, panel_selection_anchor,
// renaming_artboard, reference_point, rearrange_dirty.

/// Apply shift/meta modifier semantics to the artboards panel
/// selection. Shift extends the contiguous range from the anchor to
/// the target; meta toggles the target id in or out. Both update
/// `panel_selection_anchor` per ARTBOARDS.md §Panel Selection.
pub(crate) fn apply_artboards_panel_select_modifier(
    st: &mut crate::workspace::app_state::AppState,
    target_id: &str,
    modifier: &str,
) {
    let Some(tab) = st.tabs.get(st.active_tab) else { return; };
    let ids: Vec<String> = tab.model.document().artboards.iter()
        .map(|a| a.id.clone()).collect();
    let target_idx = ids.iter().position(|id| id == target_id);
    let Some(target_idx) = target_idx else { return; };
    let Some(sel) = st.panel_selections_mut() else { return; };

    match modifier {
        "shift" => {
            // Anchor falls back to first selected, then to target itself.
            let anchor = sel.artboards_anchor.clone()
                .or_else(|| sel.artboards.first().cloned())
                .unwrap_or_else(|| target_id.to_string());
            let anchor_idx = ids.iter().position(|id| id == &anchor)
                .unwrap_or(target_idx);
            let (lo, hi) = if anchor_idx <= target_idx {
                (anchor_idx, target_idx)
            } else {
                (target_idx, anchor_idx)
            };
            sel.artboards = ids[lo..=hi].to_vec();
            // Anchor stays put across shift-clicks (per spec).
            sel.artboards_anchor = Some(anchor);
        }
        "meta" => {
            if let Some(pos) = sel.artboards
                .iter().position(|id| id == target_id)
            {
                sel.artboards.remove(pos);
            } else {
                sel.artboards.push(target_id.to_string());
            }
            sel.artboards_anchor = Some(target_id.to_string());
        }
        _ => {}
    }
}

pub(crate) fn apply_artboards_panel_field(
    st: &mut crate::workspace::app_state::AppState,
    key: &str,
    value: &serde_json::Value,
) {
    match key {
        "artboards_panel_selection" => {
            if let serde_json::Value::Array(arr) = value {
                let ids = arr
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect();
                if let Some(sel) = st.panel_selections_mut() {
                    sel.artboards = ids;
                }
            }
        }
        "panel_selection_anchor" => {
            if let Some(sel) = st.panel_selections_mut() {
                sel.artboards_anchor = match value {
                    serde_json::Value::Null => None,
                    serde_json::Value::String(s) => Some(s.clone()),
                    _ => sel.artboards_anchor.clone(),
                };
            }
        }
        "renaming_artboard" => {
            if let Some(v) = st.panel_view_mut() {
                v.artboards_renaming = match value {
                    serde_json::Value::Null => None,
                    serde_json::Value::String(s) => Some(s.clone()),
                    _ => v.artboards_renaming.clone(),
                };
            }
        }
        "reference_point" => {
            if let Some(s) = value.as_str() {
                st.artboards_reference_point = s.to_string();
            }
        }
        "rearrange_dirty" => {
            if let Some(b) = value.as_bool() {
                st.artboards_rearrange_dirty = b;
            }
        }
        _ => {}
    }
}

// ── Artboard doc helpers (ARTBOARDS.md §Reordering) ────────────────────

// apply_artboard_override (the create/duplicate field-application) moved to
// op_apply.rs (OP_LOG.md §9 Phase P3) as `apply_artboard_field_in_place`, so the
// create path resolves each YAML expr to a JSON literal in `artboard_effects`, journals
// it in the op's `fields`, and op_apply applies the RESOLVED literals at the
// document layer (no interpreter import, mirroring P2 apply_set_artboard_field).


// move_artboards_up / move_artboards_down moved to op_apply.rs (OP_LOG.md §9
// Phase P2) as `move_artboards_up_in_place` / `move_artboards_down_in_place`
// (pure) + `apply_move_artboards_up` / `apply_move_artboards_down` (Model), so
// the production handler routes through op_apply and the harness shares the body.

// delete_element_at / insert_element_after / insert_element_at moved to
// op_apply.rs (OP_LOG.md §9 Phase P4/P5) as `apply_delete_element_at` /
// `apply_insert_element_after` / `apply_insert_element_at` (+ the P5 wrapping
// helpers `apply_wrap_in_group` / `apply_wrap_in_layer` / `apply_unpack_group_at`),
// so the structural production handlers route through op_apply (journaling a real
// op) and the replay harness shares the same mutation body. The effects that
// call them, and the `doc.clone_at` binder, are `layer_doc_effects`'s.

/// Read a top-level AppState field as a JSON value (for use with swap:).
fn get_app_state_field(key: &str, st: &crate::workspace::app_state::AppState) -> serde_json::Value {
    match key {
        "fill_color" => match st.app_default_fill {
            None => serde_json::Value::Null,
            Some(f) => serde_json::Value::String(format!("#{}", f.color.to_hex())),
        },
        "stroke_color" => match st.app_default_stroke {
            None => serde_json::Value::Null,
            Some(s) => serde_json::Value::String(format!("#{}", s.color.to_hex())),
        },
        "fill_on_top" => serde_json::Value::Bool(st.fill_on_top),
        "active_tool" => {
            serde_json::Value::String(st.active_tool.panel_state_name().to_string())
        }
        _ => {
            // Delegate stroke panel fields (stroke_cap, stroke_join, etc.)
            let panel_key = key.strip_prefix("stroke_").unwrap_or(key);
            get_stroke_field(&st.stroke_panel, panel_key)
        }
    }
}


/// Build an onclick handler from an element's behavior declarations.
/// Returns None if the element has no click behaviors.
/// True when `el` declares any click-family pointer behavior
/// (`click` / `double_click` / `click_and_wait`) — i.e. the events that
/// `build_click_handler` / `build_dblclick_handler` turn into live
/// handlers. Render arms that host arbitrary widgets (notably
/// `render_container`) gate their interactive branch on this so a
/// declared behavior is never silently dropped (the BRUSHDEAD brush-tile
/// bug, where a click-bearing container rendered as an inert `<div>`).
fn has_pointer_behavior(el: &serde_json::Value) -> bool {
    el.get("behavior")
        .and_then(|b| b.as_array())
        .map_or(false, |behaviors| {
            behaviors.iter().any(|b| {
                matches!(
                    b.get("event").and_then(|e| e.as_str()).unwrap_or("click"),
                    "click" | "double_click" | "click_and_wait"
                )
            })
        })
}

fn build_click_handler(
    el: &serde_json::Value,
    ctx: &Scope,
    rctx: &RenderCtx,
) -> Option<EventHandler<Event<MouseData>>> {
    build_mouse_event_handler(el, ctx, rctx, "click")
}

/// Build an ondoubleclick handler from an element's behavior declarations.
fn build_dblclick_handler(
    el: &serde_json::Value,
    ctx: &Scope,
    rctx: &RenderCtx,
) -> Option<EventHandler<Event<MouseData>>> {
    build_mouse_event_handler(el, ctx, rctx, "double_click")
}

/// Build a mouse event handler for a specific event type.
///
/// `click_and_wait` is treated as an alias for `double_click` here.
/// The Artboards panel uses click-and-hold semantics in spec, but we
/// route it through double-click for now (rename UX matches Finder).
/// One behavior of a click, resolved at render time: its action, its params
/// (evaluated against the render context), its inline effects, and its
/// condition (evaluated at click time).
pub(crate) type ResolvedBehavior = (
    Option<String>,
    serde_json::Map<String, serde_json::Value>,
    Vec<serde_json::Value>,
    Option<String>,
);

/// The behaviors of `el` that answer `event_name`, with their params resolved
/// against `ctx`. A `click_and_wait` behavior also answers `double_click`.
pub(crate) fn resolve_click_behaviors(
    el: &serde_json::Value,
    ctx: &serde_json::Value,
    event_name: &str,
) -> Vec<ResolvedBehavior> {
    let Some(behaviors) = el.get("behavior").and_then(|b| b.as_array()) else { return Vec::new() };
    behaviors.iter()
        .filter(|b| {
            let evt = b.get("event").and_then(|e| e.as_str()).unwrap_or("click");
            evt == event_name
                || (event_name == "double_click" && evt == "click_and_wait")
                // On a boolean kind, `click` and `change` are synonyms for the
                // press (WIDGET_EVENTS.md; `widget_commit::PRESS_EVENTS`). The
                // Gradient panel's dither checkbox declares `change`.
                || (event_name == "click" && is_boolean_kind(el)
                    && crate::interpreter::widget_commit::PRESS_EVENTS.contains(&evt))
        })
        .map(|b| {
            let action = b.get("action").and_then(|a| a.as_str()).map(|s| s.to_string());
            let condition = b.get("condition").and_then(|c| c.as_str()).map(|s| s.to_string());
            let effects = b.get("effects").and_then(|e| e.as_array()).cloned().unwrap_or_default();
            let raw_params = b.get("params").and_then(|p| p.as_object()).cloned().unwrap_or_default();
            (action, resolve_behavior_params(&raw_params, ctx), effects, condition)
        })
        .collect()
}

/// Run a click's resolved behaviors in order and return the deferred dialog
/// effects. Each behavior whose condition holds runs its inline effects, then
/// dispatches its action with the panel scope from `ctx` (the context the
/// panel body rendered with), so the action reads that panel's own keys.
/// Extracted 2026-09-26 from the click closure, where no test could reach it.
pub(crate) fn run_click_behaviors(
    actions: &[ResolvedBehavior],
    ctx: &serde_json::Value,
    st: &mut crate::workspace::app_state::AppState,
) -> Vec<serde_json::Value> {
    let mut deferred = Vec::new();
    for (action, params, effects, condition) in actions {
        if let Some(cond_expr) = condition {
            if !expr::eval(cond_expr, ctx).to_bool() {
                continue;
            }
        }
        // Run effects through the unified runner (returns deferred
        // dialog effects). Pass the click-time ctx so foreach
        // iterator vars (e.g. `swatch._index`) resolve in select
        // targets / scope_value / set: expressions. Uses
        // run_yaml_effects (the full dispatch) rather than the old
        // panel-only run_effects_with_ctx, so panel/menu clicks can
        // also foreach / doc.* / snapshot like every other surface
        // (finding #26 — the panel path previously silently dropped
        // those keys). No multi-key effect objects exist in the
        // bundle, so first-match dispatch is behavior-equivalent.
        if !effects.is_empty() {
            deferred.extend(run_yaml_effects(effects, ctx, st));
        }
        if let Some(action_name) = action {
            if action_name == "dismiss_dialog" {
                deferred.push(serde_json::json!({"close_dialog": null}));
            } else {
                deferred.extend(dispatch_action_in(action_name, params, ctx.get("panel"), st));
            }
        }
    }
    deferred
}

fn build_mouse_event_handler(
    el: &serde_json::Value,
    ctx: &Scope,
    rctx: &RenderCtx,
    event_name: &str,
) -> Option<EventHandler<Event<MouseData>>> {
    let resolved_actions = resolve_click_behaviors(el, ctx, event_name);
    if resolved_actions.is_empty() {
        return None;
    }

    let app = rctx.app.clone();
    let mut revision = rctx.revision;
    let ctx_snapshot = ctx.clone();
    let mut dialog_signal = rctx.dialog_ctx.0;
    let panel_menu = rctx.panel_menu;

    Some(EventHandler::new(move |evt: Event<MouseData>| {
        let app = app.clone();
        let actions = resolved_actions.clone();
        let mut ctx_snap = ctx_snapshot.clone();
        let at = evt.data().page_coordinates();
        // Expose click-time modifier state to yaml condition
        // expressions as `event.alt` / `event.shift` / `event.meta` /
        // `event.ctrl`. The Boolean panel uses `event.alt` to route
        // Shape Mode buttons between destructive and compound-creating
        // dispatches; future panels can consume the same namespace.
        let mods = evt.data().modifiers();
        merge_event_modifiers(&mut ctx_snap, mods.alt(), mods.shift(), mods.meta(), mods.ctrl());
        spawn(async move {
            let mut deferred_dialog_effects = Vec::new();
            let menu_request;
            {
                let mut st = app.borrow_mut();
                deferred_dialog_effects.extend(run_click_behaviors(&actions, &ctx_snap, &mut st));
                // A menu the click asked the host for (`open_menu`): taken
                // here, once, and popped up at the click as that submenu alone.
                menu_request = st.pending_menu.take().and_then(|id|
                    crate::panels::panel_menu::menu_request_target(&id, &st.workspace_layout));
            } // drop st borrow
            if let (Some((kind, addr, key)), Some(mut pm)) = (menu_request, panel_menu) {
                pm.open.set(Some(crate::panels::panel_menu_state::PanelMenuOpen {
                    kind, addr, x: at.x, y: at.y, only: Some(key),
                }));
            }

            // Apply deferred dialog effects (outside AppState borrow)
            apply_deferred_dialog_effects(&deferred_dialog_effects, &app, &mut dialog_signal);
            revision += 1;
        });
    }))
}

/// Build a mousedown handler that processes start_timer effects.
fn build_mousedown_handler(
    el: &serde_json::Value,
    ctx: &Scope,
    rctx: &RenderCtx,
) -> Option<EventHandler<Event<MouseData>>> {
    let behaviors = el.get("behavior").and_then(|b| b.as_array())?;
    let md_behaviors: Vec<&serde_json::Value> = behaviors.iter()
        .filter(|b| b.get("event").and_then(|e| e.as_str()) == Some("mouse_down"))
        .collect();
    if md_behaviors.is_empty() {
        return None;
    }

    let mut timer_specs: Vec<(String, u32, Vec<serde_json::Value>)> = Vec::new();
    for b in &md_behaviors {
        if let Some(effects) = b.get("effects").and_then(|e| e.as_array()) {
            for eff in effects {
                if let Some(st) = eff.get("start_timer").and_then(|s| s.as_object()) {
                    let id = st.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let delay = st.get("delay_ms").and_then(|v| v.as_u64()).unwrap_or(250) as u32;
                    let nested = st.get("effects").and_then(|e| e.as_array()).cloned().unwrap_or_default();
                    timer_specs.push((id, delay, nested));
                }
            }
        }
    }

    if timer_specs.is_empty() {
        return None;
    }

    let timer_ctx = rctx.timer_ctx.clone();
    let app = rctx.app.clone();
    let dialog_signal = rctx.dialog_ctx.0;
    let revision = rctx.revision;

    Some(EventHandler::new(move |evt: Event<MouseData>| {
        // Capture mouse position for popover anchoring
        let coords = evt.data().page_coordinates();
        let anchor = (coords.x, coords.y);
        for (id, delay, effects) in &timer_specs {
            super::timer::start_timer(
                &timer_ctx, id, *delay, effects.clone(),
                app.clone(), dialog_signal, revision,
                Some(anchor),
            );
        }
    }))
}

/// Build a mouseup handler that processes cancel_timer effects.
fn build_mouseup_handler(
    el: &serde_json::Value,
    _ctx: &serde_json::Value,
    rctx: &RenderCtx,
) -> Option<EventHandler<Event<MouseData>>> {
    let behaviors = el.get("behavior").and_then(|b| b.as_array())?;
    let mu_behaviors: Vec<&serde_json::Value> = behaviors.iter()
        .filter(|b| b.get("event").and_then(|e| e.as_str()) == Some("mouse_up"))
        .collect();
    if mu_behaviors.is_empty() {
        return None;
    }

    let mut cancel_ids: Vec<String> = Vec::new();
    for b in &mu_behaviors {
        if let Some(effects) = b.get("effects").and_then(|e| e.as_array()) {
            for eff in effects {
                if let Some(ct) = eff.get("cancel_timer") {
                    if let Some(id) = ct.as_str() {
                        cancel_ids.push(id.to_string());
                    }
                }
            }
        }
    }

    if cancel_ids.is_empty() {
        return None;
    }

    let timer_ctx = rctx.timer_ctx.clone();

    Some(EventHandler::new(move |_evt: Event<MouseData>| {
        for id in &cancel_ids {
            super::timer::cancel_timer(&timer_ctx, id);
        }
    }))
}


/// Parse a tool kind name from YAML (snake_case) to ToolKind.
fn parse_tool_kind(name: &str) -> Option<crate::tools::tool::ToolKind> {
    use crate::tools::tool::ToolKind;
    match name {
        "selection" => Some(ToolKind::Selection),
        "partial_selection" => Some(ToolKind::PartialSelection),
        "interior_selection" => Some(ToolKind::InteriorSelection),
        "magic_wand" => Some(ToolKind::MagicWand),
        "pen" => Some(ToolKind::Pen),
        "add_anchor" => Some(ToolKind::AddAnchorPoint),
        "delete_anchor" => Some(ToolKind::DeleteAnchorPoint),
        "anchor_point" => Some(ToolKind::AnchorPoint),
        "pencil" => Some(ToolKind::Pencil),
        "paintbrush" => Some(ToolKind::Paintbrush),
        "blob_brush" => Some(ToolKind::BlobBrush),
        "path_eraser" => Some(ToolKind::PathEraser),
        "smooth" => Some(ToolKind::Smooth),
        "type" => Some(ToolKind::Type),
        "type_on_path" => Some(ToolKind::TypeOnPath),
        "line" => Some(ToolKind::Line),
        "rect" => Some(ToolKind::Rect),
        "rounded_rect" => Some(ToolKind::RoundedRect),
        "ellipse" => Some(ToolKind::Ellipse),
        "polygon" => Some(ToolKind::Polygon),
        "star" => Some(ToolKind::Star),
        "lasso" => Some(ToolKind::Lasso),
        "scale" => Some(ToolKind::Scale),
        "rotate" => Some(ToolKind::Rotate),
        "shear" => Some(ToolKind::Shear),
        "hand" => Some(ToolKind::Hand),
        "zoom" => Some(ToolKind::Zoom),
        "artboard" => Some(ToolKind::Artboard),
        "eyedropper" => Some(ToolKind::Eyedropper),
        "gradient" => Some(ToolKind::Gradient),
        _ => None,
    }
}

/// Build a CSS style string from the element's style properties.
fn build_style(el: &serde_json::Value, ctx: &serde_json::Value) -> String {
    let Some(map) = el.get("style").and_then(|s| s.as_object()) else {
        return String::new();
    };
    let mut parts = Vec::new();

    for (key, val) in map {
        let resolved = if let Some(s) = val.as_str() {
            if s.contains("{{") {
                expr::eval_text(s, ctx)
            } else {
                s.to_string()
            }
        } else {
            val.to_string()
        };

        match key.as_str() {
            "background" => parts.push(format!("background:{resolved}")),
            "color" => parts.push(format!("color:{resolved}")),
            "border" => parts.push(format!("border:{resolved}")),
            "border_radius" => parts.push(format!("border-radius:{resolved}px")),
            "padding" => parts.push(format!("padding:{}",  pad_value(&resolved))),
            "margin" => parts.push(format!("margin:{}", pad_value(&resolved))),
            "gap" => parts.push(format!("gap:{resolved}px")),
            "width" => parts.push(format!("width:{}",  px_value(&resolved))),
            "height" => parts.push(format!("height:{}", px_value(&resolved))),
            "min_width" => parts.push(format!("min-width:{}", px_value(&resolved))),
            "min_height" => parts.push(format!("min-height:{}", px_value(&resolved))),
            "max_width" => parts.push(format!("max-width:{}", px_value(&resolved))),
            "max_height" => parts.push(format!("max-height:{}", px_value(&resolved))),
            "flex" => parts.push(format!("flex:{resolved}")),
            "opacity" => parts.push(format!("opacity:{resolved}")),
            "overflow" | "overflow_y" => {
                let css_key = key.replace('_', "-");
                parts.push(format!("{css_key}:{resolved}"));
            }
            "z_index" => parts.push(format!("z-index:{resolved}")),
            "font_size" => parts.push(format!("font-size:{resolved}px")),
            "flex_shrink" => parts.push(format!("flex-shrink:{resolved}")),
            "align_self" => {
                let v = match resolved.as_str() {
                    "start" => "flex-start",
                    "end" => "flex-end",
                    "center" => "center",
                    "stretch" => "stretch",
                    _ => &resolved,
                };
                parts.push(format!("align-self:{v}"));
            }
            "size" => {
                parts.push(format!("width:{resolved}px;height:{resolved}px"));
            }
            "alignment" => {
                let v = match resolved.as_str() {
                    "start" => "flex-start",
                    "end" => "flex-end",
                    "center" => "center",
                    "stretch" => "stretch",
                    _ => &resolved,
                };
                parts.push(format!("align-items:{v}"));
            }
            "justify" => {
                let v = match resolved.as_str() {
                    "start" => "flex-start",
                    "end" => "flex-end",
                    "center" => "center",
                    "between" => "space-between",
                    _ => &resolved,
                };
                parts.push(format!("justify-content:{v}"));
            }
            "position" => {
                // position: {x, y} → absolute positioning within parent
                if let Some(obj) = val.as_object() {
                    let x = obj.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let y = obj.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    parts.push(format!("position:absolute;left:{x}px;top:{y}px"));
                } else {
                    // position: "relative" etc.
                    parts.push(format!("position:{resolved}"));
                }
            }
            _ => {}
        }
    }
    // A YAML style's own `background` / `border` can resolve to a var() value
    // (row 120): expand it to longhands so a later style update keeps it.
    longhand_var_shorthands(&parts.join(";"))
}

/// Rewrite every `var()`-valued SHORTHAND in an inline style to its LONGHANDS
/// (STATUS-jas row 120; the static twin is `scripts/check_inline_var_shorthands.py`).
///
/// dioxus-interpreter-js 0.7.10 updates a changed `style` attribute by saving
/// each old longhand, setting the new string, and calling
/// `style.setProperty(prop, old)` for every longhand that reads empty. A
/// longhand of a `var()` shorthand always reads "" (pending substitution), so
/// that restore REMOVES it and the whole shorthand goes: measured 11-13, every
/// pane drew with no background and no border after its first update.
///
/// Exactly two shapes are rewritten, and only when the colour is a `var()`:
/// `background:<var>` becomes `background-color:<var>`, and
/// `<p>:<width> <solid|dashed|dotted> <var>` for `p` in `border`,
/// `border-top|right|bottom|left` and `outline` becomes
/// `<p>-width:<width>; <p>-style:<style>; <p>-color:<var>`, except that
/// `border` writes the FOUR side colours, because `border-color` is itself a
/// shorthand (row 125). Everything else,
/// literal shorthands and `url(...)` values included, passes through
/// byte-for-byte; the string is never split on `;`, which a data URI holds.
pub(crate) fn longhand_var_shorthands(css: &str) -> String {
    // Longest name first, so `border-top` is never read as `border`.
    const PROPS: [&str; 7] = ["border-bottom", "border-right", "border-left", "border-top", "border", "outline", "background"];
    let b = css.as_bytes();
    let mut out = String::with_capacity(css.len() + 32);
    let (mut i, mut copied) = (0usize, 0usize);
    while i < b.len() {
        let at_start = i == 0 || !(b[i - 1].is_ascii_alphabetic() || b[i - 1] == b'-');
        if at_start {
            if let Some((prop, end, text)) = PROPS.iter().find_map(|p| var_shorthand_at(css, i, p).map(|(e, t)| (*p, e, t))) {
                let _ = prop;
                out.push_str(&css[copied..i]);
                out.push_str(&text);
                i = end;
                copied = end;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&css[copied..]);
    out
}

/// At byte `i`, `prop` followed by a rewritable var() value: the byte just
/// past the value and the longhand text. `None` leaves the bytes untouched.
fn var_shorthand_at(css: &str, i: usize, prop: &str) -> Option<(usize, String)> {
    let b = css.as_bytes();
    let rest = css.get(i..)?;
    if !rest.starts_with(prop) {
        return None;
    }
    let skip_ws = |mut j: usize| { while j < b.len() && b[j] == b' ' { j += 1; } j };
    let mut j = skip_ws(i + prop.len());
    if b.get(j) != Some(&b':') {
        return None;
    }
    j = skip_ws(j + 1);
    let ends_here = |k: usize| { let k = skip_ws(k); k == b.len() || b[k] == b';' };
    if prop == "background" {
        let v_end = var_end(b, j)?;
        return ends_here(v_end).then(|| (v_end, format!("background-color:{}", &css[j..v_end])));
    }
    let w_start = j;
    while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.') { j += 1; }
    if j == w_start || !css[j..].starts_with("px") {
        return None;
    }
    j += 2;
    let width = &css[w_start..j];
    if b.get(j) != Some(&b' ') {
        return None;
    }
    j = skip_ws(j);
    let style = ["solid", "dashed", "dotted"].into_iter().find(|s| css[j..].starts_with(s))?;
    j += style.len();
    if b.get(j) != Some(&b' ') {
        return None;
    }
    j = skip_ws(j);
    let v_end = var_end(b, j)?;
    let v = &css[j..v_end];
    // `border-color` is itself a SHORTHAND (of the four side colours), so a
    // var() in it is lost the same way (row 125): `border` writes all four.
    let colour = if prop == "border" {
        format!("border-top-color:{v}; border-right-color:{v}; border-bottom-color:{v}; border-left-color:{v}")
    } else {
        format!("{prop}-color:{v}")
    };
    ends_here(v_end).then(|| (v_end, format!("{prop}-width:{width}; {prop}-style:{style}; {colour}")))
}

/// The byte just past a `var(--name)` or `var(--name, fallback)` starting at
/// `j`, the fallback balanced in parentheses (`rgba(...)`).
fn var_end(b: &[u8], j: usize) -> Option<usize> {
    if !b.get(j..)?.starts_with(b"var(--") {
        return None;
    }
    let (mut k, mut depth) = (j + 4, 1usize);
    while k < b.len() {
        match b[k] {
            b'(' => depth += 1,
            b')' => { depth -= 1; if depth == 0 { return Some(k + 1); } }
            _ => {}
        }
        k += 1;
    }
    None
}

#[cfg(test)]
mod longhand_var_shorthand_tests {
    use super::longhand_var_shorthands as l;

    #[test]
    fn a_var_background_becomes_background_color() {
        assert_eq!(l("left:2px;background:var(--jas-pane-bg,#3c3c3c);z-index:3"), // css-shorthand-fixture
                   "left:2px;background-color:var(--jas-pane-bg,#3c3c3c);z-index:3");
        assert_eq!(l("background: var(--jas-check-bg)"), "background-color:var(--jas-check-bg)"); // css-shorthand-fixture
    }

    #[test]
    fn a_var_border_and_its_sides_and_outline_become_three_longhands() {
        assert_eq!(l("border:1px solid var(--jas-border,#555);"), // css-shorthand-fixture
                   "border-width:1px; border-style:solid; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);");
        assert_eq!(l("a:b;border-bottom:2px dashed var(--x)"), // css-shorthand-fixture
                   "a:b;border-bottom-width:2px; border-bottom-style:dashed; border-bottom-color:var(--x)");
        assert_eq!(l("outline: 1px dotted var(--jas-accent,#4a90d9);"), // css-shorthand-fixture
                   "outline-width:1px; outline-style:dotted; outline-color:var(--jas-accent,#4a90d9);");
    }

    #[test]
    fn a_var_fallback_with_parentheses_is_one_value() {
        assert_eq!(l("background:var(--jas-pane-shadow,rgba(0,0,0,0.3));"), // css-shorthand-fixture
                   "background-color:var(--jas-pane-shadow,rgba(0,0,0,0.3));");
    }

    /// The pass-through half: what must NOT change, byte for byte.
    #[test]
    fn literals_longhands_urls_and_other_properties_pass_through() {
        for s in [
            "background:transparent;border:1px solid #555",
            "background-color:var(--x);border-top-color:var(--y); border-right-color:var(--y); border-bottom-color:var(--y); border-left-color:var(--y)",
            "border-bottom-color:var(--x)",
            "box-shadow:4px 4px 12px var(--jas-pane-shadow,rgba(0,0,0,0.3))",
            "background:url(\"data:image/svg+xml;utf8,<svg/>\") no-repeat",
            "border:6px solid var(--x) inset", // css-shorthand-fixture
            "",
        ] {
            assert_eq!(l(s), s, "must pass through unchanged");
        }
    }

    /// Through the two callers: a YAML style and a colour swatch.
    #[test]
    fn build_style_and_swatch_style_return_longhands() {
        let el = serde_json::json!({"style": {"border": "1px solid var(--app-border,#555)"}});
        assert_eq!(super::build_style(&el, &serde_json::json!({})),
                   "border-width:1px; border-style:solid; border-top-color:var(--app-border,#555); border-right-color:var(--app-border,#555); border-bottom-color:var(--app-border,#555); border-left-color:var(--app-border,#555)");
        let style = super::swatch_style(16, "#fff", super::SwatchBorder::Placeholder, false, "", "");
        assert!(style.contains("border-width:1px; border-style:dashed; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);"), "{style}");
        assert!(!style.contains("border:1px dashed var("), "{style}");
    }
}

fn px_value(v: &str) -> String {
    if v.parse::<f64>().is_ok() {
        format!("{v}px")
    } else {
        v.to_string()
    }
}

fn pad_value(v: &str) -> String {
    let parts: Vec<&str> = v.split_whitespace().collect();
    parts.iter()
        .map(|p| if p.parse::<f64>().is_ok() { format!("{p}px") } else { p.to_string() })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Evaluate a bind expression and return initial visibility.
fn is_visible(el: &serde_json::Value, ctx: &serde_json::Value) -> bool {
    if let Some(bind) = el.get("bind").and_then(|b| b.as_object()) {
        if let Some(vis_expr) = bind.get("visible").and_then(|v| v.as_str()) {
            let result = expr::eval(vis_expr, ctx);
            return result.to_bool();
        }
    }
    true
}

/// Get the element ID attribute.
fn get_id(el: &serde_json::Value) -> String {
    el.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string()
}

/// Extract the dialog state field name from a bind expression like "dialog.field".
fn dialog_field(bind_expr: &str) -> String {
    bind_expr.strip_prefix("dialog.").unwrap_or("").to_string()
}

/// Classify a bind expression as dialog, panel, or state field.
#[derive(Clone)]
enum BindTarget {
    Dialog(String),
    Panel(String),
    None,
}

/// Read the "value" bind expression from an element.
///
/// Supports two YAML forms:
///   `bind: "dialog.x"` — bare string (dialogs / templates often use this)
///   `bind: { value: "dialog.x" }` — object form (panels use this)
fn read_bind_value(el: &serde_json::Value) -> &str {
    el.get("bind")
        .and_then(|b| {
            b.get("value")
                .and_then(|v| v.as_str())
                .or_else(|| b.as_str())
        })
        .unwrap_or("")
}

fn classify_bind(bind_expr: &str) -> BindTarget {
    if let Some(field) = bind_expr.strip_prefix("dialog.") {
        BindTarget::Dialog(field.to_string())
    } else if let Some(field) = bind_expr.strip_prefix("panel.") {
        BindTarget::Panel(field.to_string())
    } else {
        BindTarget::None
    }
}

// ── Element renderers ────────────────────────────────────────

/// The CSS that lays a container's children out. A cell of a 12-column row
/// (`col`) stands as Bootstrap's class places it, and its children stack as
/// blocks; but a cell that says `layout: row` is a row all the same (row 647:
/// the Gradient panel's Type and Stroke buttons stood in a column).
fn container_flow(el: &serde_json::Value) -> &'static str {
    let etype = el.get("type").and_then(|t| t.as_str()).unwrap_or("container");
    let row = el.get("layout").and_then(|l| l.as_str()) == Some("row");
    let cell = el.get("col").and_then(|c| c.as_u64()).is_some();
    match (cell, etype == "row", row) {
        (true, true, _) | (true, false, false) => "",
        (_, false, false) => "display:flex;flex-direction:column;",
        _ => "display:flex;flex-direction:row;",
    }
}

fn render_container(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    let id = get_id(el);
    let etype = el.get("type").and_then(|t| t.as_str()).unwrap_or("container");
    let base_style = build_style(el, ctx);
    // bind.background — Artboards panel rows use this to highlight
    // the panel-selected rows from `active_document.artboards_panel_selection_ids`.
    // Expressions may embed `{{theme.colors.X}}` template segments
    // (string literals interpolated before the if/then/else evaluates),
    // so run eval_text first to substitute, then eval the result.
    let bind_bg = el
        .get("bind")
        .and_then(|b| b.get("background"))
        .and_then(|v| v.as_str())
        .map(|expr_str| {
            let substituted = expr::eval_text(expr_str, ctx);
            let val = expr::eval(&substituted, ctx);
            match val {
                Value::Str(s) => s,
                Value::Color(c) => c,
                _ => String::new(),
            }
        })
        .filter(|s| !s.is_empty())
        .map(|s| format!("background:{s};"))
        .unwrap_or_default();
    // Bootstrap grid: col: N → class="col-N", type: row → class="row"
    // Neutralize Bootstrap's gutter (--bs-gutter-x default 1.5rem = 24px,
    // which gives row margin-left: -12px and col padding-left: 12px). The
    // negative row margin makes col children overflow the parent's content
    // box on the left when the parent's padding is < 12px (e.g. cp_content
    // uses padding:4). Setting --bs-gutter-x:0 keeps the col flex sizing
    // (col-3 still = 25%) but removes the offset so cols sit flush with
    // the row's parent's content edge.
    let col_class = el.get("col").and_then(|c| c.as_u64())
        .map(|c| format!("col-{c}"))
        .unwrap_or_default();
    let row_class = if etype == "row" { "row" } else { "" };
    // style-fragment: fixed per element (`etype` is the element's own YAML type)
    let gutter_reset = if etype == "row" { "--bs-gutter-x:0;" } else { "" };
    // If any child uses position: {x, y}, this container needs position:relative
    let has_abs_children = el.get("children")
        .and_then(|c| c.as_array())
        .map_or(false, |children| {
            children.iter().any(|c| {
                c.get("style")
                    .and_then(|s| s.get("position"))
                    .map_or(false, |p| p.is_object())
            })
        });
    // style-fragment: fixed per element (its YAML children's positioning)
    let pos_style = if has_abs_children { "position:relative;" } else { "" };
    // Apply default text color if not explicitly set in the element's style
    let has_color = el.get("style")
        .and_then(|s| s.as_object())
        .map_or(false, |m| m.contains_key("color"));
    let color_default = if has_color { "" } else { "color:var(--jas-text,#ccc);" };
    let visible = is_visible(el, ctx);
    let flex_dir = container_flow(el);
    // A container may carry its own `behavior` list — the brush tile is a
    // `type: container` with click (select + set stroke_brush + apply) and
    // double_click (open options). Wire those the same way icon_button /
    // color_swatch do; without this the tile rendered as an inert <div>
    // and clicks did nothing at all (the BRUSHDEAD bug). Only interactive
    // containers pay for the listeners — the vast majority (plain layout
    // wrappers) take the no-listener branch below.
    let on_click = build_click_handler(el, ctx, rctx);
    let on_dblclick = build_dblclick_handler(el, ctx, rctx);
    let on_mousedown = build_mousedown_handler(el, ctx, rctx);
    let on_mouseup = build_mouseup_handler(el, ctx, rctx);
    // `has_pointer_behavior` is the same predicate the BRUSHDEAD pin
    // asserts for the brush tile — gate the interactive branch on it (plus
    // any mouse_down/up timer behaviors) so the tested contract and the
    // live wiring decision are one and the same.
    let interactive =
        has_pointer_behavior(el) || on_mousedown.is_some() || on_mouseup.is_some();
    // style-fragment: fixed per element (its declared behaviours)
    let cursor = if interactive { "cursor:pointer;" } else { "" };

    // bind.selected_in: draw the 2px accent outline when this tile's
    // identity is a member of the bound list (shared with color_swatch via
    // eval_selected_in). Appended last so it overrides the base border.
    // An OUTLINE, not a border: the off branch must state its value (a
    // fragment absent from the new style is RESTORED by dioxus's style
    // update, row 121), and `border:none` would erase the tile's own border.
    // The inset offset keeps the 2px ring inside the tile, as the border was.
    let selected_border = if eval_selected_in(el, ctx) {
        "outline:2px solid #007aff;outline-offset:-2px;"
    } else {
        "outline:none;outline-offset:0;"
    };

    let style = if visible {
        format!("{flex_dir}{pos_style}{color_default}{gutter_reset}{base_style};{bind_bg}{cursor}{selected_border}")
    } else {
        format!("display:none;{pos_style}{color_default}{gutter_reset}{base_style};{bind_bg}{cursor}{selected_border}")
    };
    let css_class = format!("{row_class} {col_class}").trim().to_string();
    let children = render_children(el, ctx, rctx);
    // Row 316 (309d): a container with a summary is a named group, on both
    // branches (`None` renders no attribute).
    let (ax_role, ax_name) = container_ax(el, ctx);

    if interactive {
        rsx! {
            div {
                id: "{id}",
                class: "{css_class}",
                style: "{style}",
                role: ax_role,
                "aria-label": ax_name,
                onclick:move |evt| { if let Some(ref h) = on_click { h.call(evt); } },
                ondoubleclick: move |evt| { if let Some(ref h) = on_dblclick { h.call(evt); } },
                onmousedown: move |evt| { if let Some(ref h) = on_mousedown { h.call(evt); } },
                onmouseup: move |evt| { if let Some(ref h) = on_mouseup { h.call(evt); } },
                for child in children {
                    {child}
                }
            }
        }
    } else {
        rsx! {
            div {
                id: "{id}",
                class: "{css_class}",
                style: "{style}",
                role: ax_role,
                "aria-label": ax_name,
                for child in children {
                    {child}
                }
            }
        }
    }
}

fn render_grid(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    let id = get_id(el);
    let cols = el.get("cols").and_then(|c| c.as_u64()).unwrap_or(2);
    let gap = el.get("gap").and_then(|g| g.as_u64()).unwrap_or(0);
    let base_style = build_style(el, ctx);
    let style = format!(
        "display:grid;grid-template-columns:repeat({cols},1fr);gap:{gap}px;{base_style}"
    );
    let children = render_children(el, ctx, rctx);

    rsx! {
        div {
            id: "{id}",
            style: "{style}",
            for child in children {
                {child}
            }
        }
    }
}

fn render_text(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    let id = get_id(el);
    let content = el.get("content").and_then(|c| c.as_str()).unwrap_or("");
    let text = if content.contains("{{") {
        expr::eval_text(content, ctx)
    } else {
        content.to_string()
    };
    let style = build_style(el, ctx);
    let visibility_style = if is_visible(el, ctx) { "" } else { "display:none;" };

    // Only attach onclick when the element actually has click behavior;
    // adding a no-op onclick to every span widens the wbindgen surface
    // (each event listener registered with the DOM has overhead) without
    // gain. Clickable text rows pay for the handler; static labels do not.
    let on_click = build_click_handler(el, ctx, rctx);
    let on_dblclick = build_dblclick_handler(el, ctx, rctx);
    let interactive = on_click.is_some() || on_dblclick.is_some();
    if interactive {
        rsx! {
            span {
                id: "{id}",
                style: "cursor:pointer;{visibility_style}{style}",
                onclick: move |evt| { if let Some(ref h) = on_click { h.call(evt); } },
                ondoubleclick: move |evt| { if let Some(ref h) = on_dblclick { h.call(evt); } },
                "{text}"
            }
        }
    } else {
        rsx! {
            span {
                id: "{id}",
                style: "{visibility_style}{style}",
                "{text}"
            }
        }
    }
}

/// Render a non-interactive icon display. The icon name is looked up
/// in the icons map (ctx first, then the cached workspace), same as
/// `render_icon_button`. Every plain icon is decoration (e.g. the Character
/// panel's row markers, the Layers search magnifier): the control beside it
/// carries the name, so the icon is hidden from a screen reader (row 331).
fn render_icon(el: &serde_json::Value, ctx: &Scope) -> Element {
    let id = get_id(el);
    let style = build_style(el, ctx);
    let icon_name = el.get("name").and_then(|i| i.as_str()).unwrap_or("");
    let ws_for_icons = super::workspace::Workspace::load();
    let icon_svg = if !icon_name.is_empty() {
        let icon_from_ctx = ctx.get("icons").and_then(|i| i.get(icon_name));
        let icon_from_ws = ws_for_icons.as_ref().and_then(|ws| ws.icons().get(icon_name));
        if let Some(icon_def) = icon_from_ctx.or(icon_from_ws) {
            let viewbox = icon_def.get("viewbox").and_then(|v| v.as_str()).unwrap_or("0 0 16 16");
            let svg_inner = icon_def.get("svg").and_then(|v| v.as_str()).unwrap_or("");
            format!(r#"<svg viewBox="{viewbox}" width="100%" height="100%" xmlns="http://www.w3.org/2000/svg">{svg_inner}</svg>"#)
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    // Row 331: a plain `icon` is DECORATION (`leaf_name_kinds.yaml`: it takes no
    // summary), so it is hidden from a screen reader with its glyph. Without
    // this the div read as an unnamed `generic` and the svg as an unnamed
    // `image`, a stop with nothing to say (GUIEYES `search_icon_decorative`).
    // Row 332: the rule reads the fixture's `decoration` column.
    rsx! {
        div {
            id: "{id}",
            "aria-hidden": decoration_hidden("icon"),
            "data-decoration": decoration_mark("icon"),
            style: "display:inline-flex;align-items:center;justify-content:center;{style}",
            dangerous_inner_html: "{icon_svg}",
        }
    }
}

/// Run a button's shorthand `action` (used by dialog OK / Cancel / Apply
/// buttons) against `st` and the open dialog stack `dialog`.
pub(crate) fn click_dialog_action_button(
    action: &str,
    params: &serde_json::Map<String, serde_json::Value>,
    st: &mut crate::workspace::app_state::AppState,
    dialog: &mut Option<super::dialog_state::DialogState>,
) {
    if action == "dismiss_dialog" {
        *dialog = dialog.take().and_then(|ds| super::dialog_view::return_to_parent(ds, None));
    } else {
        // Snapshot dialog state before dispatching (for confirm actions)
        let dialog_snapshot = dialog.as_ref().map(|ds| {
            let mut snap = serde_json::Map::new();
            // Include computed values via eval_context
            for (k, v) in ds.eval_context() {
                snap.insert(k, v);
            }
            // Include dialog params (mode, library, index, etc.)
            for (k, v) in &ds.params {
                snap.insert(format!("_param_{k}"), v.clone());
            }
            snap
        });
        // Evaluate string-valued params against the dialog
        // state + the DIALOG's own params (not the button's
        // own params) so `params: { show: "dialog.show",
        // layer_id: "param.layer_id" }` resolves the strings
        // to the values the user actually selected. Without
        // this the action sees param.show = "dialog.show"
        // (a non-empty string), always truthy — show=false
        // never propagated.
        let evaluated_params: serde_json::Map<String, serde_json::Value>
            = if let Some(ref snap) = dialog_snapshot {
                let mut dialog_obj = serde_json::Map::new();
                let mut dialog_params_obj = serde_json::Map::new();
                for (k, v) in snap {
                    if let Some(stripped) = k.strip_prefix("_param_") {
                        dialog_params_obj.insert(stripped.to_string(), v.clone());
                    } else {
                        dialog_obj.insert(k.clone(), v.clone());
                    }
                }
                let eval_ctx = serde_json::json!({
                    "dialog": dialog_obj,
                    "param": dialog_params_obj,
                });
                let mut out = serde_json::Map::new();
                for (k, v) in params {
                    let resolved = if let Some(s) = v.as_str() {
                        super::effects::value_to_json(
                            &super::expr::eval(s, &eval_ctx)
                        )
                    } else {
                        v.clone()
                    };
                    out.insert(k.clone(), resolved);
                }
                out
            } else {
                params.clone()
            };
        // For confirm actions, apply dialog state to app state
        if let Some(ref snap) = dialog_snapshot {
            apply_dialog_confirm(action, snap, st);
        }
        let deferred = dispatch_action_in_dialog(action, &evaluated_params, None, Some(dialog), st);
        apply_deferred_dialog_effects_to(&deferred, st, dialog);
    }
}

fn render_button(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    let id = get_id(el);
    let static_label = el.get("label").and_then(|l| l.as_str()).unwrap_or("");
    // bind.label: expression whose evaluated string replaces the
    // static label. Used by op_make_mask to flip between "Make Mask"
    // and "Release" based on selection_has_mask. See OPACITY.md § States.
    let label: String = if let Some(expr_str) = el.get("bind").and_then(|b| b.get("label")).and_then(|v| v.as_str()) {
        match expr::eval(expr_str, ctx) {
            Value::Str(s) => s,
            _ => static_label.to_string(),
        }
    } else {
        static_label.to_string()
    };
    let style = build_style(el, ctx);

    // Evaluate bind.disabled. When true, the button is rendered dimmed
    // and pointer-events are disabled so the click handler is inert.
    // Mirrors the render_icon_button pattern; used by dialog OK buttons
    // gated on a non-empty input (e.g. swatch_library_save).
    let bind_disabled = el.get("bind")
        .and_then(|b| b.get("disabled"))
        .and_then(|v| v.as_str())
        .map(|expr_str| expr::eval(expr_str, ctx).to_bool())
        .unwrap_or(false);
    // A fragment absent from the new style is RESTORED by dioxus's style update
    // (row 121), so the off branch states its value.
    let disabled_style = if bind_disabled {
        "opacity:0.35;pointer-events:none;"
    } else {
        "opacity:1;pointer-events:auto;"
    };

    // Try behavior array first, then shorthand action property
    let on_click = build_click_handler(el, ctx, rctx).or_else(|| {
        let action = el.get("action").and_then(|a| a.as_str())?.to_string();
        let app = rctx.app.clone();
        let mut revision = rctx.revision;
        let mut dialog_signal = rctx.dialog_ctx.0;
        let params = el.get("params").and_then(|p| p.as_object()).cloned().unwrap_or_default();
        Some(EventHandler::new(move |_evt: Event<MouseData>| {
            let app = app.clone();
            let action = action.clone();
            let params = params.clone();
            spawn(async move {
                let mut dialog = dialog_signal();
                let had_dialog = dialog.is_some();
                {
                    let mut st = app.borrow_mut();
                    click_dialog_action_button(&action, &params, &mut st, &mut dialog);
                }
                if had_dialog || dialog.is_some() {
                    dialog_signal.set(dialog);
                }
                revision += 1;
            });
        }))
    });

    if let Some(handler) = on_click {
        rsx! { button { id: "{id}", class: "jas-focusable", style: "{disabled_style}{style}", onclick: handler, "{label}" } }
    } else {
        rsx! { button { id: "{id}", class: "jas-focusable", style: "{disabled_style}{style}", "{label}" } }
    }
}

// The options resolver and the tool-slot test are shared with the engine's
// panel door: `super::tool_options`.
use super::tool_options::{is_toolbar_tool_slot, tool_options_dest_for_yaml_id, ToolOptionsDest};

/// Map a YAML panel id (the value of `tool_options_panel`) to its
/// `PanelKind`, derived from the compiled bundle's `panels` map (every
/// `<id>_panel_content` declared under `workspace/panels/*.yaml`) via the
/// canonical `parse_panel_kind` / `panel_kind_str` round-trip. Returns `None`
/// when the id is not a declared bundle panel or has no matching `PanelKind`
/// — the toolbar dblclick is then a silent no-op.
fn panel_id_to_kind(id: &str) -> Option<PanelKind> {
    let ws = super::workspace::Workspace::load()?;
    ws.data().get("panels")?.get(&format!("{id}_panel_content"))?;
    let kind = crate::workspace::layout_apply::parse_panel_kind(id);
    if crate::workspace::layout_apply::panel_kind_str(kind) == id {
        Some(kind)
    } else {
        None
    }
}

/// Resolve an icon_button's checked state and the color its highlight uses
/// WHEN checked, from `bind.checked` + `style.checked_bg` against the render
/// ctx. Returns `(checked, checked_bg_color)`.
///
/// The highlight is NOT baked into the root div's `style` string. The div
/// carries a dedicated `data-checked` attribute (this bool) plus a
/// `--jas-check-bg` custom property (this color), and the app stylesheet's
/// `.jas-icon-button[data-checked="true"] { background: var(--jas-check-bg) }`
/// rule paints it (app.rs). Driving on/off from that ONE dedicated attribute
/// — rather than a `background:` fragment buried in a multi-segment formatted
/// `style` value — means a toggle flips a single attribute on a node whose
/// identity is STABLE (`key: "{id}"`): Dioxus flushes that value reliably (the
/// same way the glyph's `dangerous_inner_html` child always re-rendered), and
/// nothing remounts.
///
/// This replaces the prior CHAINGLOW remedy, which keyed the div on
/// `{id}-{checked}-{disabled}`. That key DID land the fresh highlight — but
/// only by remounting the whole node on every checked/disabled flip, which
/// destroyed the focused element on keyboard activation (breaking Tab-nav
/// continuity — keyboard.rs relies on the focused widget, and there is no
/// focus restoration for `.jas-focusable` divs) and split a toolbar slot's
/// double-click across two DOM nodes (click1 selects the tool, flipping
/// `checked` and remounting before click2, suppressing the dblclick).
/// `checked_bg_color` is constant across a toggle, so it never needs to
/// re-flush mid-interaction — only `data-checked` moves.
///
/// Extracted so the checked decision has a headless test target
/// (render_icon_button returns an Element that needs component context).
fn icon_button_check_state(el: &serde_json::Value, ctx: &serde_json::Value) -> (bool, String) {
    let checked = el
        .get("bind")
        .and_then(|b| b.get("checked"))
        .and_then(|v| v.as_str())
        .map(|expr_str| expr::eval(expr_str, ctx).to_bool())
        .unwrap_or(false);

    // Resolve checked_bg from the style spec, substituting {{...}} templates.
    // Every shipped icon_button uses `{{theme.colors.button_checked}}`, and
    // the unset default is that same #505050; a literal color in
    // `style.checked_bg` is honored too (it rides the --jas-check-bg property).
    let checked_bg = if let Some(raw) = el.get("style").and_then(|s| s.get("checked_bg")).and_then(|v| v.as_str()) {
        let resolved = if raw.contains("{{") { expr::eval_text(raw, ctx) } else { raw.to_string() };
        if resolved.is_empty() || resolved.contains("{{") {
            "#505050".to_string()
        } else {
            resolved
        }
    } else {
        "#505050".to_string()
    };
    (checked, checked_bg)
}

fn render_icon_button(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: an icon button's face is a picture, so its summary is its name.
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    let summary = el.get("summary").and_then(|s| s.as_str()).unwrap_or("");
    let style = build_style(el, ctx);

    // Evaluate bind.checked + resolve the highlight color. The highlight is
    // applied by CSS via the `data-checked` attribute + `--jas-check-bg`
    // property set on the root div below — NOT by a background fragment in
    // the style string — so the toggle flips one attribute on a stable node.
    let (checked, checked_bg) = icon_button_check_state(el, ctx);
    // Evaluate bind.disabled to grey the button out. Used by
    // op_link_indicator to disable while the selection has no mask.
    let disabled = if let Some(expr_str) = el.get("bind").and_then(|b| b.get("disabled")).and_then(|v| v.as_str()) {
        expr::eval(expr_str, ctx).to_bool()
    } else {
        false
    };

    // Resolve the icon name. Resolution order:
    //   1. ``bind.icon`` (yaml expression) — used by Opacity panel's
    //      op_link_indicator to flip glyphs based on mask.linked.
    //   2. ``alternates.items`` lookup by ``state.active_tool`` — for
    //      toolbar slots that share a button with multiple tools
    //      (shape / pen / pencil / arrow / text / hand). Without this
    //      the slot stays stuck on the default icon after picking a
    //      different alternate from the long-press menu.
    //   3. The static ``icon`` field on the element.
    let static_icon_raw = el.get("icon").and_then(|i| i.as_str()).unwrap_or("").to_string();
    // Evaluate {{...}} templates in the icon field so YAML can flip
    // icons via expressions (e.g. chain_linked / chain_broken on the
    // Artboard Options dialog's lock toggle).
    let static_icon = if static_icon_raw.contains("{{") {
        expr::eval_text(&static_icon_raw, ctx)
    } else {
        static_icon_raw
    };
    let icon_name: String = if let Some(expr_str) = el.get("bind").and_then(|b| b.get("icon")).and_then(|v| v.as_str()) {
        match expr::eval(expr_str, ctx) {
            Value::Str(s) => s,
            _ => static_icon.clone(),
        }
    } else if let Some(items) = el.get("alternates").and_then(|a| a.get("items")).and_then(|i| i.as_array()) {
        let active = match expr::eval("state.active_tool", ctx) {
            Value::Str(s) => s,
            _ => String::new(),
        };
        items.iter()
            .find_map(|item| {
                let id = item.get("id").and_then(|v| v.as_str())?;
                let icon = item.get("icon").and_then(|v| v.as_str())?;
                (id == active).then(|| icon.to_string())
            })
            .unwrap_or_else(|| static_icon.clone())
    } else {
        static_icon.clone()
    };
    let icon_name = icon_name.as_str();
    // Resolve icon pixel size from style.size (default 32, matching
    // Flask). The SVG renders at 0.75 × size so the icon has natural
    // padding inside the button — without this the icon stretches to
    // the button's content area, which balloons in dialogs that set
    // width:"100%" with no height (e.g. tool_alternates entries).
    let icon_size_px: f64 = el
        .get("style")
        .and_then(|s| s.get("size"))
        .map(|v| {
            if let Some(n) = v.as_f64() { n }
            else if let Some(s) = v.as_str() {
                let s = if s.contains("{{") { expr::eval_text(s, ctx) } else { s.to_string() };
                s.trim_end_matches("px").parse::<f64>().unwrap_or(32.0)
            } else { 32.0 }
        })
        .unwrap_or(32.0);
    // Tool buttons (toolbar slots + long-press flyout items) render the
    // glyph at the FULL literal style.size — toolbar 32, flyout 28 —
    // matching OCaml (toolbar honors the literal tool_button size; the
    // flyout uses its scoped 28 default). Every other icon_button (panel
    // op_* buttons, dialog toggles) keeps the 0.75 reduction so panel
    // icons stay at their smaller default. Detection is by behavior, not
    // panel_kind:
    //   • Toolbar slot — `action: select_tool` (every layout.yaml slot).
    //   • Flyout item  — a `set: { active_tool: ... }` effect AND a
    //     `close_dialog` effect (every tool_alternates.yaml item). The
    //     close_dialog clause excludes the color picker's `cp_eyedropper`
    //     button, which also sets active_tool but is a dialog control
    //     (it uses `action: dismiss_dialog`, no close_dialog effect) and
    //     must keep its 0.75-reduced size.
    let is_tool_button = el
        .get("behavior")
        .and_then(|b| b.as_array())
        .map(|behaviors| {
            behaviors.iter().any(|b| {
                // Toolbar slot: `action: select_tool`.
                let is_select_tool_action = b
                    .get("action")
                    .and_then(|a| a.as_str())
                    .map(|a| a == "select_tool")
                    .unwrap_or(false);
                // Flyout item: effects that BOTH set active_tool and
                // close the dialog.
                let (sets_active_tool, closes_dialog) = b
                    .get("effects")
                    .and_then(|e| e.as_array())
                    .map(|effects| {
                        let sets = effects.iter().any(|eff| {
                            eff.get("set")
                                .and_then(|s| s.get("active_tool"))
                                .is_some()
                        });
                        let closes = effects
                            .iter()
                            .any(|eff| eff.get("close_dialog").is_some());
                        (sets, closes)
                    })
                    .unwrap_or((false, false));
                is_select_tool_action || (sets_active_tool && closes_dialog)
            })
        })
        .unwrap_or(false);
    let svg_px = if is_tool_button {
        icon_size_px.round() as i64
    } else {
        (icon_size_px * 0.75).round() as i64
    };
    // Look up icon from ctx first, then fall back to cached workspace
    let ws_for_icons = super::workspace::Workspace::load();
    let icon_svg = if !icon_name.is_empty() {
        let icon_from_ctx = ctx.get("icons").and_then(|i| i.get(icon_name));
        let icon_from_ws = ws_for_icons.as_ref().and_then(|ws| ws.icons().get(icon_name));
        if let Some(icon_def) = icon_from_ctx.or(icon_from_ws) {
            let viewbox = icon_def.get("viewbox").and_then(|v| v.as_str()).unwrap_or("0 0 16 16");
            let svg_inner = icon_def.get("svg").and_then(|v| v.as_str()).unwrap_or("");
            format!(r#"<svg viewBox="{viewbox}" width="{svg_px}" height="{svg_px}" xmlns="http://www.w3.org/2000/svg">{svg_inner}</svg>"#)
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    // Static label, rendered alongside the icon when present (the
    // tool_alternates flyout buttons specify both `icon` and `label`
    // and expect a row layout — see workspace/dialogs/tool_alternates.yaml).
    // Toolbar buttons omit `label` entirely and stay icon-only.
    let label_text = el.get("label").and_then(|l| l.as_str()).unwrap_or("").to_string();

    let on_click = build_click_handler(el, ctx, rctx);
    let on_mousedown = build_mousedown_handler(el, ctx, rctx);
    let on_mouseup = build_mouseup_handler(el, ctx, rctx);

    // Double-clicking a TOOLBAR TOOL SLOT opens the ACTIVE tool's
    // options. The destination is active-tool-dynamic (it depends on
    // state.active_tool at click time, not on this button), so this is
    // a native handler reading AppState rather than a declarative
    // behavior. Scoped to toolbar tool slots only — panels' op_*
    // buttons, dialog toggles, and long-press flyout items return false
    // from is_toolbar_tool_slot and get no dblclick. This restores the
    // pre-bundle native toolbar's 3-path dispatch (panel/action/dialog).
    let tool_options_dblclick: Option<EventHandler<Event<MouseData>>> =
        if is_toolbar_tool_slot(el) {
            let app = rctx.app.clone();
            let mut revision = rctx.revision;
            let mut dialog_signal = rctx.dialog_ctx.0;
            Some(EventHandler::new(move |evt: Event<MouseData>| {
                evt.stop_propagation();
                let app = app.clone();
                spawn(async move {
                    // Resolve the active tool's options destination from
                    // the bundle. Read active_tool under a short borrow.
                    let dest = {
                        let st = app.borrow();
                        let yaml_id = st.active_tool.panel_state_name();
                        tool_options_dest_for_yaml_id(yaml_id)
                    };
                    let Some(dest) = dest else { return }; // no-op
                    match dest {
                        ToolOptionsDest::Panel(panel_id) => {
                            let Some(kind) = panel_id_to_kind(&panel_id) else { return };
                            {
                                let mut st = app.borrow_mut();
                                crate::workspace::layout_apply::layout_apply(
                                    &mut st.workspace_layout,
                                    &crate::workspace::layout_apply::op_show_panel(kind),
                                );
                                if kind == PanelKind::Color {
                                    // COLOR.md §Panel initialization:
                                    // mode resets to HSB on each reopen.
                                    st.color_panel_mode =
                                        crate::workspace::color_panel_view::ColorMode::Hsb;
                                }
                            }
                            revision += 1;
                        }
                        ToolOptionsDest::Action(action_id) => {
                            {
                                let mut st = app.borrow_mut();
                                let empty = serde_json::Map::new();
                                dispatch_action(&action_id, &empty, &mut st);
                            }
                            revision += 1;
                        }
                        ToolOptionsDest::Dialog(dlg_id) => {
                            let (live_state, outer_scope) = {
                                let st = app.borrow();
                                (
                                    crate::workspace::dock_panel::build_live_state_map(&st),
                                    build_dialog_outer_scope(&st),
                                )
                            };
                            let empty = serde_json::Map::new();
                            super::dialog_view::open_dialog_over(
                                &mut dialog_signal, &dlg_id, &empty, &live_state, &outer_scope, None);
                            revision += 1;
                        }
                    }
                });
            }))
        } else {
            None
        };
    // Disabled styling: grey out + block pointer events so the
    // button doesn't respond to clicks. Opacity panel's
    // LINK_INDICATOR disables itself when the selection has no mask.
    // Both branches set the same properties so Dioxus's diff always
    // updates the style attribute on transition (empty fallback let
    // stale opacity:0.35 persist in the DOM when disabled flipped to
    // false).
    let disabled_style = if disabled {
        "opacity:0.35;pointer-events:none;"
    } else {
        "opacity:1;pointer-events:auto;"
    };

    let layout_style = if !label_text.is_empty() {
        // Icon + label flyout button (tool_alternates).
        "display:flex;align-items:center;"
    } else {
        // Icon-only toolbar button — keep flex centering so the icon
        // sits in the middle of the fixed-size button.
        "display:flex;align-items:center;justify-content:center;"
    };
    // Toolbar slots that declare `alternates:` show a small filled
    // triangle in the lower-right corner so the user knows long-press
    // reveals more tools. Mirrors Flask _render_icon_button.
    let has_alternates = el.get("alternates")
        .map(|v| !v.is_null())
        .unwrap_or(false);
    let triangle_html: String = if has_alternates {
        let tri = 5;
        format!(
            r#"<svg width="{tri}" height="{tri}" viewBox="0 0 {tri} {tri}" xmlns="http://www.w3.org/2000/svg"><path d="M {tri} {tri} L 0 {tri} L {tri} 0 Z" fill="var(--jas-text,#cccccc)"/></svg>"#
        )
    } else {
        String::new()
    };
    // style-fragment: fixed per element (the tool's declared alternates)
    let position_style = if has_alternates {
        "position:relative;"
    } else {
        ""
    };
    // Keyboard activation: icon-button is a <div>, which doesn't get
    // keyboard focus or Enter/Space activation for free the way <button>
    // does. tabindex=0 makes it focusable (-1 when disabled drops it
    // out of the tab cycle); onkeydown re-dispatches a DOM .click() so
    // the same onclick handler runs. preventDefault on Space stops the
    // page from scrolling.
    let tabindex_val: &str = if disabled { "-1" } else { "0" };
    let id_for_keydown = id.clone();
    rsx! {
        div {
            // STABLE identity: key on the widget id ALONE so a state change
            // never remounts the node. The checked highlight is driven by the
            // `data-checked` attribute + the app stylesheet rule
            // `.jas-icon-button[data-checked="true"]`, so toggling flips one
            // dedicated attribute on THIS same persistent node — Dioxus
            // flushes that reliably (as it always did the glyph's
            // `dangerous_inner_html` tint) with no remount. That preserves
            // keyboard focus across Enter/Space activation (keyboard.rs
            // Tab-nav continuity) and keeps a toolbar slot's double-click on
            // ONE DOM node even though click1 flips active_tool/checked.
            // (CHAINGLOW had keyed this on `{{id}}-{{checked}}-{{disabled}}`;
            // that remounted on every flip, destroying the focused node and
            // splitting the dblclick target between click1 and click2.)
            key: "{id}",
            id: "{id}",
            class: "jas-focusable jas-icon-button",
            "data-checked": "{checked}",
            role: "button",
            "aria-label": ax_name.clone(),
            tabindex: "{tabindex_val}",
            // `--jas-check-bg` is the highlight color the stylesheet paints
            // when data-checked is "true"; it is constant across a toggle
            // (only data-checked moves), so it never needs to re-flush
            // mid-interaction. The `background:` itself is NOT in this string.
            style: "{position_style}{layout_style}cursor:pointer;--jas-check-bg:{checked_bg};{disabled_style}{style}",
            title: "{summary}",
            onclick: move |evt| { if let Some(ref h) = on_click { h.call(evt); } },
            onmousedown: move |evt| { if let Some(ref h) = on_mousedown { h.call(evt); } },
            onmouseup: move |evt| { if let Some(ref h) = on_mouseup { h.call(evt); } },
            ondoubleclick: move |evt| { if let Some(ref h) = tool_options_dblclick { h.call(evt); } },
            onkeydown: move |evt: Event<KeyboardData>| {
                if disabled { return; }
                let key = evt.data().key();
                let is_space = matches!(&key, dioxus::prelude::Key::Character(c) if c == " ");
                if key == dioxus::prelude::Key::Enter || is_space {
                    evt.prevent_default();
                    // Row 352: the key is the button's. Bubbling on, Space
                    // reached the app's Space arm (the Hand tool's spacebar
                    // pass-through), which saved the old tool as `prior` and
                    // restored it on keyup, so Space selected nothing; Enter
                    // reached the active tool's own Enter. As the tree buttons'
                    // `activate_on_enter_or_space` does (row 347).
                    evt.stop_propagation();
                    #[cfg(target_arch = "wasm32")]
                    {
                        use wasm_bindgen::JsCast;
                        if let Some(node) = web_sys::window()
                            .and_then(|w| w.document())
                            .and_then(|d| d.get_element_by_id(&id_for_keydown))
                            .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
                        {
                            node.click();
                        }
                    }
                }
            },
            if !icon_svg.is_empty() {
                div {
                    style: "flex-shrink:0;display:inline-flex;",
                    dangerous_inner_html: "{icon_svg}",
                }
            }
            if !label_text.is_empty() {
                span { style: "font-size:12px;", "{label_text}" }
            } else if icon_svg.is_empty() {
                span { style: "font-size:10px;", "{summary}" }
            }
            if !triangle_html.is_empty() {
                span {
                    style: "position:absolute;right:0;bottom:0;line-height:0;pointer-events:none;",
                    dangerous_inner_html: "{triangle_html}",
                }
            }
        }
    }
}

/// Horizontal group of icon-only toggle buttons. Exactly one option
/// is highlighted at a time, determined by `bind.value`. Clicking an
/// option fires the `change` behavior with the option's value as
/// `event.value`. Used by the Artboard Options dialog's Orientation
/// row (portrait / landscape).
fn render_icon_button_group(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the group's accessible name, and each option's (its label, or
    // the group's when that is empty).
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    let style = build_style(el, ctx);
    let options = el.get("options").and_then(|o| o.as_array()).cloned().unwrap_or_default();
    let bind_expr = el.get("bind").and_then(|b| b.get("value")).and_then(|v| v.as_str()).unwrap_or("");
    let current_value = if bind_expr.is_empty() {
        String::new()
    } else {
        match expr::eval(bind_expr, ctx) {
            Value::Str(s) => s,
            _ => String::new(),
        }
    };
    let dlg_field = dialog_field(bind_expr);
    let el_for_parse = if !dlg_field.is_empty() { el.clone() } else { serde_json::Value::Null };
    let mut dialog_signal = rctx.dialog_ctx.0;
    let app = rctx.app.clone();
    let mut revision = rctx.revision;
    let ws_for_icons = super::workspace::Workspace::load();
    let svg_px: i64 = 14;

    // Pre-compute behaviors for `change` events so each button can
    // dispatch them with its own `event.value` injected into ctx.
    let change_behaviors: Vec<serde_json::Value> = el.get("behavior")
        .and_then(|b| b.as_array())
        .map(|arr| {
            arr.iter()
                .filter(|b| b.get("event").and_then(|e| e.as_str()) == Some("change"))
                .cloned()
                .collect()
        })
        .unwrap_or_default();

    let buttons: Vec<Element> = options.iter().enumerate().map(|(i, opt)| {
        let icon_name = opt.get("icon").and_then(|v| v.as_str()).unwrap_or("");
        let value = opt.get("value")
            .and_then(|v| v.as_str().map(|s| s.to_string())
                .or_else(|| Some(v.to_string())))
            .unwrap_or_default();
        let icon_svg = ws_for_icons.as_ref()
            .and_then(|ws| ws.icons().get(icon_name))
            .map(|d| {
                let viewbox = d.get("viewbox").and_then(|v| v.as_str()).unwrap_or("0 0 16 16");
                let inner = d.get("svg").and_then(|v| v.as_str()).unwrap_or("");
                format!(r#"<svg viewBox="{viewbox}" width="{svg_px}" height="{svg_px}" xmlns="http://www.w3.org/2000/svg">{inner}</svg>"#)
            })
            .unwrap_or_default();
        let active = value == current_value;
        let option_label = opt.get("label").and_then(|v| v.as_str()).unwrap_or("");
        let option_name = crate::interpreter::foreach::option_ax_name(option_label, ax_name.as_deref());
        // The inactive option states its colour, or the option left would keep
        // its highlight: dioxus's style update restores a dropped fragment (row 121).
        let bg = if active { "background:#505050;" } else { "background:transparent;" };
        let key = format!("{id}-{i}");
        let dlg_field = dlg_field.clone();
        let el_for_parse = el_for_parse.clone();
        let value_for_dlg = opt.get("value")
            .and_then(super::widget_commit::option_text)
            .unwrap_or_else(|| value.clone());
        let value_for_log = value.clone();
        let app_for_click = app.clone();
        let behaviors = change_behaviors.clone();
        let ctx_snapshot = ctx.clone();
        rsx! {
            div {
                key: "{key}",
                role: "radio",
                "aria-checked": "{active}",
                "aria-label": option_name,
                style: "display:flex;align-items:center;justify-content:center;width:24px;height:20px;border-width:1px; border-style:solid; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);border-radius:2px;cursor:pointer;{bg}",
                onclick: move |_| {
                    // Dialog binding: write the chosen value into the dialog state.
                    if !dlg_field.is_empty() {
                        if let Some(mut ds) = dialog_signal() {
                            if commit_dialog_input(&el_for_parse, &dlg_field, &value_for_dlg, &mut ds).is_some() {
                                dialog_signal.set(Some(ds));
                            }
                        }
                    }
                    // Behavior dispatch: inject event.value into ctx, then
                    // fire any matching change actions through dispatch_action.
                    let mut ctx_snap = ctx_snapshot.clone();
                    if let serde_json::Value::Object(obj) = &mut *ctx_snap {
                        obj.insert("event".to_string(), serde_json::json!({
                            "value": value_for_log,
                        }));
                    }
                    let app = app_for_click.clone();
                    let behaviors = behaviors.clone();
                    spawn(async move {
                        let mut st = app.borrow_mut();
                        for b in behaviors.iter().filter(|b| behavior_condition_holds(b, &ctx_snap)) {
                            let action = b.get("action").and_then(|a| a.as_str()).map(|s| s.to_string());
                            let raw_params = b.get("params").and_then(|p| p.as_object()).cloned().unwrap_or_default();
                            let mut resolved_params = serde_json::Map::new();
                            for (k, v) in &raw_params {
                                let val = if let Some(s) = v.as_str() {
                                    super::effects::value_to_json(&super::expr::eval(s, &ctx_snap))
                                } else {
                                    v.clone()
                                };
                                resolved_params.insert(k.clone(), val);
                            }
                            if let Some(name) = action {
                                dispatch_action(&name, &resolved_params, &mut st);
                            }
                        }
                        revision += 1;
                    });
                },
                div { style: "display:inline-flex;", dangerous_inner_html: "{icon_svg}" }
            }
        }
    }).collect();

    rsx! {
        div {
            id: "{id}",
            role: "radiogroup",
            "aria-label": ax_name,
            style: "display:flex;flex-direction:row;gap:4px;{style}",
            for b in buttons { {b} }
        }
    }
}

/// 3×3 grid of anchor buttons. Exactly one is highlighted; clicking
/// another writes its value back via the `change` behavior. Used by
/// the Artboard Options dialog's reference-point picker. The values
/// are positional names: top_left, top_center, ..., bottom_right.
fn render_reference_point_widget(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the group's accessible name, and each option's (its label, or
    // the group's when that is empty).
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    let bind_expr = el.get("bind").and_then(|b| b.get("value")).and_then(|v| v.as_str()).unwrap_or("");
    let current_value = if bind_expr.is_empty() {
        "center".to_string()
    } else {
        match expr::eval(bind_expr, ctx) {
            Value::Str(s) => s,
            _ => "center".to_string(),
        }
    };
    let app = rctx.app.clone();
    let mut revision = rctx.revision;
    let change_behaviors: Vec<serde_json::Value> = el.get("behavior")
        .and_then(|b| b.as_array())
        .map(|arr| {
            arr.iter()
                .filter(|b| b.get("event").and_then(|e| e.as_str()) == Some("change"))
                .cloned()
                .collect()
        })
        .unwrap_or_default();

    // The KIND's nine anchors, row by row (WIDGET_EVENTS.md, Parsing).
    let anchors = super::widget_commit::REFERENCE_POINT_ANCHORS;
    let cells: Vec<Element> = anchors.iter().zip(super::widget_commit::REFERENCE_POINT_ANCHOR_LABELS).map(|(name, label)| {
        let active = *name == current_value;
        let key = format!("{id}-{name}");
        // Row 328: a cell is named, and titled, by its anchor's human label.
        let cell_name = crate::interpreter::foreach::option_ax_name(label, ax_name.as_deref());
        let value_str = name.to_string();
        let app_for_click = app.clone();
        let behaviors = change_behaviors.clone();
        let ctx_snapshot = ctx.clone();
        let bg = if active { "background-color:var(--jas-accent,#4a90d9);" } else { "background:transparent;" };
        rsx! {
            div {
                key: "{key}",
                title: "{label}",
                role: "radio",
                "aria-checked": "{active}",
                "aria-label": cell_name,
                style: "width:8px;height:8px;border-width:1px; border-style:solid; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);border-radius:1px;cursor:pointer;{bg}",
                onclick: move |_| {
                    let mut ctx_snap = ctx_snapshot.clone();
                    if let serde_json::Value::Object(obj) = &mut *ctx_snap {
                        obj.insert("event".to_string(), serde_json::json!({
                            "value": value_str,
                        }));
                    }
                    let app = app_for_click.clone();
                    let behaviors = behaviors.clone();
                    spawn(async move {
                        let mut st = app.borrow_mut();
                        for b in behaviors.iter().filter(|b| behavior_condition_holds(b, &ctx_snap)) {
                            let action = b.get("action").and_then(|a| a.as_str()).map(|s| s.to_string());
                            let raw_params = b.get("params").and_then(|p| p.as_object()).cloned().unwrap_or_default();
                            let mut resolved_params = serde_json::Map::new();
                            for (k, v) in &raw_params {
                                let val = if let Some(s) = v.as_str() {
                                    super::effects::value_to_json(&super::expr::eval(s, &ctx_snap))
                                } else {
                                    v.clone()
                                };
                                resolved_params.insert(k.clone(), val);
                            }
                            if let Some(name) = action {
                                dispatch_action(&name, &resolved_params, &mut st);
                            }
                        }
                        revision += 1;
                    });
                },
            }
        }
    }).collect();

    rsx! {
        div {
            id: "{id}",
            role: "radiogroup",
            "aria-label": ax_name,
            style: "display:grid;grid-template-columns:repeat(3,8px);grid-template-rows:repeat(3,8px);gap:2px;",
            for c in cells { {c} }
        }
    }
}

/// A slider's inline style: it takes the row's remaining width (`flex:1`), then
/// the element's own declared style.
fn slider_style(style: &str) -> String {
    // min-width:0 lets it shrink below the browser's intrinsic range width
    // (row 66), so a row's number input and unit stay inside it.
    format!("flex:1;min-width:0;{style}")
}

fn render_slider(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the leaf's accessible name, on the control itself.
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    let min = el.get("min").and_then(|m| m.as_i64()).unwrap_or(0);
    let max = el.get("max").and_then(|m| m.as_i64()).unwrap_or(100);
    let step = el.get("step").and_then(|s| s.as_i64()).unwrap_or(1);
    let style = build_style(el, ctx);

    let slider_panel_kind = rctx.panel_kind;
    let bind_expr = el.get("bind").and_then(|b| b.get("value")).and_then(|v| v.as_str()).unwrap_or("");
    let panel_field = bind_expr.strip_prefix("panel.").or_else(|| {
        bind_expr.strip_prefix("{{panel.").and_then(|s| s.strip_suffix("}}"))
    }).unwrap_or("").to_string();
    let dlg_field = dialog_field(bind_expr);
    let el_for_parse = if !dlg_field.is_empty() { el.clone() } else { serde_json::Value::Null };

    // Get initial value from bind
    let value = if !bind_expr.is_empty() {
        let result = expr::eval(bind_expr, ctx);
        match result {
            Value::Number(n) => n as i64,
            _ => min,
        }
    } else {
        min
    };

    let disabled = if let Some(dis_expr) = el.get("bind").and_then(|b| b.get("disabled")).and_then(|v| v.as_str()) {
        expr::eval(dis_expr, ctx).to_bool()
    } else {
        false
    };

    let app = rctx.app.clone();
    let mut revision = rctx.revision;
    let mut dialog_signal = rctx.dialog_ctx.0;
    let panel = ctx.get("panel").cloned().unwrap_or(serde_json::Value::Null);

    rsx! {
        input {
            "aria-label": ax_name.clone(),
            id: "{id}",
            r#type: "range",
            min: "{min}",
            max: "{max}",
            step: "{step}",
            // Controlled `value:` so external state writes (hex
            // commit, swatch click, mode-equivalent recompute) move
            // the thumb. `initial_value:` would leave the input as
            // an uncontrolled element after first render, so the
            // thumb would stay stuck on the original value. A keyed
            // remount works for one-shot inputs (number_input) but
            // breaks slider drag — the DOM element is destroyed mid-
            // drag, the pointer capture is lost, and the user can't
            // continue the drag past the first oninput.
            value: "{value}",
            disabled: disabled,
            style: "{slider_style(&style)}",
            // oninput fires on every drag tick — use the "live"
            // setter that updates the canvas color but skips the
            // recent-colors push (CLR-070). onchange fires on
            // pointer-up and commits the final color (full
            // set_active_color, which dedupes + adds to recent).
            oninput: {
                let app = app.clone();
                let mut revision = revision;
                let panel = panel.clone();
                let panel_field = panel_field.clone();
                let dlg_field = dlg_field.clone();
                let el_for_parse = el_for_parse.clone();
                move |evt: Event<FormData>| {
                    let raw_val = evt.value();
                    if !dlg_field.is_empty() {
                        if let Some(mut ds) = dialog_signal() {
                            if commit_dialog_input(&el_for_parse, &dlg_field, &raw_val, &mut ds).is_some() {
                                dialog_signal.set(Some(ds));
                            }
                        }
                        revision += 1;
                        return;
                    }
                    let new_val: f64 = raw_val.parse().unwrap_or(0.0);
                    if panel_field.is_empty() { return; }
                    let color = compute_color_from_panel(&panel_field, new_val, &panel);
                    if let Some(color) = color {
                        let app = app.clone();
                        let mut revision = revision;
                        spawn(async move {
                            app.borrow_mut().set_active_color_live(color);
                            revision += 1;
                        });
                    }
                }
            },
            onchange: move |evt: Event<FormData>| {
                let new_val: f64 = evt.value().parse().unwrap_or(0.0);
                if !dlg_field.is_empty() { return; }
                if panel_field.is_empty() { return; }
                let color = compute_color_from_panel(&panel_field, new_val, &panel);
                let app = app.clone();
                let mut revision = revision;
                let panel_field = panel_field.clone();
                spawn(async move {
                    match color {
                        Some(color) => app.borrow_mut().set_active_color(color),
                        // Not a colour field: the panel's own write (row 175).
                        None => commit_panel_slider_value(
                            &mut app.borrow_mut(), slider_panel_kind, &panel_field, new_val),
                    }
                    revision += 1;
                });
            },
        }
    }
}

/// A panel slider's committed value when it is not a Color field: the panel's
/// own write (`commit_panel_field`), the one the field beside it makes. The
/// Opacity slider (row 175) writes the selection through the Properties law
/// this way. Nothing without a panel kind, so a stray slider never writes the
/// Stroke panel (`commit_panel_field`'s `None` arm).
pub(crate) fn commit_panel_slider_value(
    st: &mut crate::workspace::app_state::AppState,
    panel_kind: Option<PanelKind>,
    field: &str,
    value: f64,
) {
    if panel_kind.is_none() { return; }
    commit_panel_field(st, panel_kind, field, &serde_json::json!(value));
}

/// Compute a color from panel state with one field changed.
///
/// The arithmetic MOVED to `interpreter::color_util::color_from_panel_edit`
/// (2026-08-25, S-C.2) and this is now the `Color`-typed adapter over it. It was
/// `feature = "web"`-gated here, so the native FFI shell's colour-drag tick
/// could not reach it and would have had to re-derive the same rules — which is
/// the COLORTIERS shape (`664040` vs `664141` for the same drag) with the two
/// implementations inside ONE port instead of across two.
///
/// It sits beside `panel_channels`, the read half it inverts, for the reason
/// that function's docstring already gives. `super::widget_commit` is the same
/// move for the same reason. **No behaviour changed:** the body was extracted
/// verbatim and returns floats, which this wraps.
fn compute_color_from_panel(field: &str, new_val: f64, panel: &serde_json::Value) -> Option<crate::geometry::element::Color> {
    use crate::geometry::element::Color;
    crate::interpreter::color_util::color_from_panel_edit(field, new_val, panel)
        .map(|(r, g, b)| Color::rgb(r, g, b))
}

// The widget commit rules themselves live in `super::widget_commit`, outside
// this `feature = "web"` module, so the corpus can run them natively:
// `clamp_to_declared` (the declared-bounds clamp) and `number_input_commit`
// (that clamp on top of the reference's numeric-string grammar).
use super::widget_commit::{clamp_to_declared, number_input_commit};

/// A committed value written to a PANEL field: the web app's panel-write
/// host (FB wave 2b, A10), one copy for the input handlers whose per-panel
/// writes were identical (`number_input`, `length_input`, `select`,
/// `icon_select`, `combo_box`). Each panel family writes its own struct and
/// applies the field to the selection (Properties has no struct and applies
/// only); a panel with no family writes nothing.
/// `number_input` keeps its Color and Align arms before calling this.
/// `text_input` and `toggle` keep their own blocks: their Stroke arms write
/// the struct without applying it.
fn commit_panel_field(
    st: &mut crate::workspace::app_state::AppState,
    panel_kind: Option<PanelKind>,
    f: &str,
    v: &serde_json::Value,
) {
    match panel_kind {
        Some(PanelKind::Character) => {
            set_character_field(&mut st.character_panel, f, v);
            st.character_panel_post_write(f);
            st.apply_character_panel_to_selection(f);
        }
        Some(PanelKind::Paragraph) => {
            // Sync first so untouched fields hold the selection's current
            // values, not stale panel state, before the new field is set and
            // the whole panel is re-applied.
            st.sync_paragraph_panel_from_selection();
            set_paragraph_field(&mut st.paragraph_panel, f, v);
            st.apply_paragraph_panel_to_selection();
        }
        Some(PanelKind::Stroke) | None => {
            set_stroke_field(&mut st.stroke_panel, f, v);
            st.apply_stroke_panel_to_selection(f);
        }
        Some(PanelKind::Opacity) => {
            set_opacity_field(&mut st.opacity_panel, f, v);
            // Opacity and blend mode write the SELECTION through the Properties
            // law, the mapping the engine's panel door uses (`panel_behavior.rs`,
            // since W2b-8). The value passes through as the panel holds it
            // (PERCENT for opacity; `properties_host` divides by 100). Until
            // 2026-11-06 this arm was panel-local, so on the web an Opacity edit
            // changed nothing on the canvas (web level 2: 2 scripts).
            if let Some(prop) = super::properties_host::opacity_prop_key(f) {
                if let Some(tab) = st.tabs.get_mut(st.active_tab) {
                    super::properties_host::apply_field(&mut tab.model, prop, v, false);
                }
            }
        }
        // The fields are derived from the selection, so there is no struct to
        // write: the edit goes to the selection (W2b-P).
        Some(PanelKind::Properties) => apply_properties_panel_field(st, f, v),
        // Artboards, Layers, Swatches: no-op until their per-panel state
        // structs land. Drops the edit silently rather than corrupting stroke
        // state.
        _ => {}
    }
}

/// The text a `number_input` shows for `value` (WIDGET_EVENTS.md §Showing a
/// number): at most four decimals, trailing zeros removed, one rule with the
/// Mac (`fmtNum`) and the panel plan's `display`.
fn number_input_text(value: f64) -> String {
    crate::interpreter::character_host::fmt_num(value)
}

fn render_number_input(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the leaf's accessible name, on the control itself.
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    let min = el.get("min").and_then(|m| m.as_f64()).unwrap_or(0.0);
    let max = el.get("max").and_then(|m| m.as_f64()).unwrap_or(100.0);
    // Declared bounds drive clamp-on-commit. Undeclared → no clamp (e.g.
    // Tracking is signed and has no yaml-declared min/max).
    let min_clamp = el.get("min").and_then(|m| m.as_f64());
    let max_clamp = el.get("max").and_then(|m| m.as_f64());
    // HTML <input type="number"> defaults to step=1 (integers only).
    // Read the YAML step if present; fall back to "any" so fields
    // without an explicit step accept arbitrary decimals.
    let step_attr: String = match el.get("step").and_then(|s| s.as_f64()) {
        Some(n) => format!("{n}"),
        None => "any".to_string(),
    };
    let style = build_style(el, ctx);

    let bind_expr = read_bind_value(el);
    let value: f64 = if !bind_expr.is_empty() {
        let result = expr::eval(bind_expr, ctx);
        match result {
            Value::Number(n) => n,
            _ => min,
        }
    } else {
        min
    };

    let bind_target = classify_bind(bind_expr);
    let mut dialog_signal = rctx.dialog_ctx.0;
    let app = rctx.app.clone();
    let mut revision = rctx.revision;

    // Panel bindings: commit on Enter/blur only, don't fight with re-renders.
    // Dialog bindings: controlled value with live updates.
    //
    // Dispatch the write to the correct per-panel state struct based on
    // the enclosing panel's kind (set by render_panel on rctx). Stroke
    // keeps its existing weight → app_default_stroke sync; Character
    // pushes changes through apply_character_panel_to_selection.
    let panel_kind = rctx.panel_kind;
    let panel_for_color = ctx.get("panel").cloned().unwrap_or(serde_json::Value::Null);
    let panel_handler = if let BindTarget::Panel(ref field) = bind_target {
        let f = field.clone();
        let app = app.clone();
        let mut revision = revision;
        let panel_ctx = panel_for_color.clone();
        Some(EventHandler::new(move |evt: Event<FormData>| {
            // Text the reference would refuse for a number-typed field writes
            // NOTHING, rather than the 0.0 an `unwrap_or` used to commit.
            let Some(new_val) = number_input_commit(&evt.value(), min_clamp, max_clamp) else {
                return;
            };
            let f = f.clone();
            let app = app.clone();
            let mut revision = revision;
            let panel_ctx = panel_ctx.clone();
            spawn(async move {
                {
                    let mut st = app.borrow_mut();
                    match panel_kind {
                        Some(PanelKind::Color) => {
                            // Slider value-box edits commit by
                            // mixing the typed channel with the
                            // other channels from current panel
                            // state, then routing through
                            // set_active_color (push-to-recent).
                            // The slider's own oninput uses
                            // set_active_color_live; this path is
                            // the type-Enter or Tab commit and
                            // matches a pointer-up.
                            if let Some(color) = compute_color_from_panel(&f, new_val, &panel_ctx) {
                                st.set_active_color(color);
                            }
                        }
                        Some(PanelKind::Align) => {
                            // Align panel's only number_input is the
                            // explicit-spacing pt value, used when
                            // Align To is Key Object and a key is
                            // designated. Field is
                            // distribute_spacing_value in the YAML
                            // but maps to AlignPanelState's
                            // distribute_spacing.
                            if f == "distribute_spacing_value"
                                || f == "distribute_spacing" {
                                st.align_panel.distribute_spacing = new_val;
                            }
                        }
                        _ => commit_panel_field(&mut st, panel_kind, &f, &serde_json::json!(new_val)),
                    }
                }
                // Bump revision after the state mutation completes so the
                // re-render reads the clamped value, not the pre-mutation one.
                revision += 1;
            });
        }))
    } else { None };

    // WIDGET_EVENTS.md §Showing a number (row 183): the text shown is
    // `fmt_num`'s; the remount key keeps the raw value.
    let shown = number_input_text(value);
    if panel_handler.is_some() {
        rsx! {
            input {
                "aria-label": ax_name.clone(),
                // Key on the state value forces remount whenever the bound
                // state changes, so clamp-on-commit and external writes
                // are reflected in the DOM `.value` (which HTML inputs
                // otherwise keep stuck on the typed text).
                key: "{id}-{value}",
                id: "{id}",
                class: "jas-focusable",
                r#type: "number",
                min: "{min}",
                max: "{max}",
                step: "{step_attr}",
                value: "{shown}",
                // flex-shrink:0 — when the parent row sets `flex:1`
                // on the slider, the slider's flex-grow eats remaining
                // space but the default flex-shrink:1 on the
                // number_input lets it collapse to ~16px on narrow
                // rows. Pinning shrink to 0 keeps the input at its
                // declared yaml width regardless of row width.
                // box-sizing:border-box so the yaml `width` includes
                // the border + padding, matching the visual size the
                // author asked for.
                style: "{number_input_style(&style)}",
                onchange: move |evt: Event<FormData>| {
                    if let Some(ref h) = panel_handler { h.call(evt); }
                },
            }
        }
    } else {
        rsx! {
            input {
                "aria-label": ax_name.clone(),
                id: "{id}",
                class: "jas-focusable",
                r#type: "number",
                min: "{min}",
                max: "{max}",
                step: "{step_attr}",
                value: "{shown}",
                style: "min-width:0;color:var(--jas-text,#ccc);background-color:var(--jas-pane-bg-dark,#333);border-width:1px; border-style:solid; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);{style}",
                oninput: move |evt: Event<FormData>| {
                    // Same commit rule as the panel branch above and as
                    // JasSwift's `renderNumberInput`: accepted by the
                    // reference's numeric-string grammar, then clamped to the
                    // declared bounds; anything else writes nothing (risk R9).
                    let Some(new_val) = number_input_commit(&evt.value(), min_clamp, max_clamp)
                    else {
                        return;
                    };
                    if let BindTarget::Dialog(ref field) = bind_target {
                        if let Some(mut ds) = dialog_signal() {
                            ds.set_value(field, serde_json::json!(new_val));
                            dialog_signal.set(Some(ds));
                        }
                    }
                    revision += 1;
                },
            }
        }
    }
}

/// Unit-aware length input — see UNIT_INPUTS.md.
///
/// Stored value is a `f64` in pt; the input displays it formatted with
/// the field's `unit:` suffix. On change the entered string is parsed
/// (any supported unit), validated against `min:` / `max:` (in pt),
/// and routed to the same per-panel dispatch as `number_input`. An
/// empty entry on a `nullable: true` widget commits `None`; on a
/// non-nullable widget it reverts.
/// A length input's inline style (both branches), then the element's own
/// declared style.
fn length_input_style(style: &str) -> String {
    format!("min-width:0;max-width:100%;box-sizing:border-box;color:var(--jas-text,#ccc);background-color:var(--jas-pane-bg-dark,#333);border-width:1px; border-style:solid; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);{style}")
}

fn render_length_input(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the leaf's accessible name, on the control itself.
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    use super::length;

    let id = get_id(el);
    let unit = el.get("unit").and_then(|u| u.as_str()).unwrap_or("pt").to_string();
    let precision = el
        .get("precision")
        .and_then(|p| p.as_u64())
        .map(|p| p as usize)
        .unwrap_or(2);
    let placeholder = el.get("placeholder").and_then(|p| p.as_str()).unwrap_or("").to_string();
    let nullable = el.get("nullable").and_then(|n| n.as_bool()).unwrap_or(false);
    let min_clamp = el.get("min").and_then(|m| m.as_f64());
    let max_clamp = el.get("max").and_then(|m| m.as_f64());
    let style = build_style(el, ctx);

    let bind_expr = el
        .get("bind")
        .and_then(|b| b.get("value"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let pt_value: Option<f64> = if !bind_expr.is_empty() {
        match expr::eval(bind_expr, ctx) {
            Value::Number(n) => Some(n),
            Value::Null => None,
            _ => None,
        }
    } else {
        None
    };
    let display_value = length::format(pt_value, &unit, precision);

    let bind_target = classify_bind(bind_expr);
    let panel_kind = rctx.panel_kind;
    let app = rctx.app.clone();
    let mut revision = rctx.revision;

    // Identity-coupled key forces remount when the underlying pt value
    // changes (clamp-on-commit, external writes), pulling the displayed
    // string back in lockstep — same trick `render_number_input` uses.
    let key_value = pt_value
        .map(|n| format!("{n:.6}"))
        .unwrap_or_else(|| "null".into());
    let key = format!("{id}-{key_value}");

    // Prebuild the per-frame closure inputs so the handler doesn't
    // close over the whole RenderCtx.
    let panel_handler = if let BindTarget::Panel(ref field) = bind_target {
        let f = field.clone();
        let app = app.clone();
        let unit = unit.clone();
        let mut revision = revision;
        Some(EventHandler::new(move |evt: Event<FormData>| {
            let entered = evt.value();
            // Empty / whitespace path.
            let trimmed = entered.trim();
            if trimmed.is_empty() {
                if !nullable {
                    // Revert via revision bump — re-render reads the
                    // bound state's current value back into the input.
                    revision += 1;
                    return;
                }
                // Nullable: write None via the same per-panel dispatch
                // as a numeric write below.
                let f = f.clone();
                let app = app.clone();
                let mut revision = revision;
                spawn(async move {
                    {
                        let mut st = app.borrow_mut();
                        match panel_kind {
                            Some(PanelKind::Character) => {
                                // Character panel ``leading`` is Auto when
                                // the element's line_height is empty;
                                // clearing the field re-derives the
                                // Auto-tracked value from the ELEMENT's own
                                // font size (× 1.2) and the apply pipeline
                                // writes it back out as the empty element
                                // attribute. Reading the element (not the
                                // panel's size field) is what makes this
                                // port's cleared leading equal to Swift's
                                // and the reference's ABSENT leading, which
                                // their optional panel state can express and
                                // this one's plain f64 cannot. No other
                                // Character field is nullable yet.
                                if f == "leading" {
                                    st.character_panel.leading =
                                        st.character_auto_leading();
                                    st.apply_character_panel_to_selection(&f);
                                }
                            }
                            Some(PanelKind::Stroke) | None => {
                                set_stroke_field(&mut st.stroke_panel, &f, &serde_json::Value::Null);
                                st.apply_stroke_panel_to_selection(&f);
                            }
                            _ => {}
                        }
                    }
                    revision += 1;
                });
                return;
            }
            let Some(mut new_val) = length::parse(&entered, &unit) else {
                // Reject — bump revision so the input redisplays the
                // bound state's current value.
                revision += 1;
                return;
            };
            let new_val = clamp_to_declared(new_val, min_clamp, max_clamp);
            let f = f.clone();
            let app = app.clone();
            let mut revision = revision;
            spawn(async move {
                {
                    let mut st = app.borrow_mut();
                    // Weight goes through set_stroke_field like every other
                    // field; the apply propagates it to both new-element
                    // defaults.
                    commit_panel_field(&mut st, panel_kind, &f, &serde_json::json!(new_val));
                }
                revision += 1;
            });
        }))
    } else {
        None
    };

    if panel_handler.is_some() {
        rsx! {
            input {
                "aria-label": ax_name.clone(),
                key: "{key}",
                id: "{id}",
                r#type: "text",
                placeholder: "{placeholder}",
                value: "{display_value}",
                style: "{length_input_style(&style)}",
                onchange: move |evt: Event<FormData>| {
                    if let Some(ref h) = panel_handler { h.call(evt); }
                },
            }
        }
    } else {
        // Non-panel binding (dialog, none) — render read-only display.
        // Dialog support for length_input lands when the first dialog
        // length field needs it; for now treat as a passive display.
        rsx! {
            input {
                "aria-label": ax_name.clone(),
                id: "{id}",
                r#type: "text",
                placeholder: "{placeholder}",
                value: "{display_value}",
                readonly: true,
                style: "{length_input_style(&style)}",
                oninput: move |_evt: Event<FormData>| {
                    revision += 1;
                },
            }
        }
    }
}

fn render_text_input(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the leaf's accessible name, on the control itself.
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    let placeholder = el.get("placeholder").and_then(|p| p.as_str()).unwrap_or("");
    let style = build_style(el, ctx);
    let visibility_style = if is_visible(el, ctx) { "" } else { "display:none;" };

    let bind_expr = read_bind_value(el);
    let value = if !bind_expr.is_empty() {
        let result = expr::eval(bind_expr, ctx);
        match result {
            Value::Str(s) => s,
            Value::Color(c) => c,
            Value::Number(n) => format!("{n}"),
            _ => String::new(),
        }
    } else {
        String::new()
    };

    let bind_target = classify_bind(bind_expr);
    let mut dialog_signal = rctx.dialog_ctx.0;
    let mut revision = rctx.revision;
    let app = rctx.app.clone();
    // Row 276: the one computed-bind door's captures (computed_bind_door).
    let ctx_snapshot = ctx.clone();
    let el_for_commit = if declares_commit_behavior(el) { el.clone() } else { serde_json::Value::Null };
    let app_for_input = app.clone();
    let panel_kind = rctx.panel_kind;
    // Special case: layers panel search binding
    let is_search = bind_expr == "panel.search_query";
    // Does this widget DECLARE `event: input`? That declaration -- not an id --
    // is what makes an input commit live (council Q3.1).
    // See the `key:` comment below -- a live-commit input must not key on its
    // own value, or it remounts itself out from under the caret.
    let dom_key = if el
        .get("behavior")
        .and_then(|b| b.as_array())
        .map(|arr| arr.iter().any(|b| {
            b.get("event").and_then(|e| e.as_str()) == Some("input")
        }))
        .unwrap_or(false)
    {
        format!("{id}-live")
    } else {
        format!("{id}-{value}")
    };
    let has_input_behavior = el
        .get("behavior")
        .and_then(|b| b.as_array())
        .map(|arr| arr.iter().any(|b| {
            b.get("event").and_then(|e| e.as_str()) == Some("input")
        }))
        .unwrap_or(false);
    let el_for_input = el.clone();
    let ctx_for_input = ctx.clone();
    let field_for_input = bind_expr
        .strip_prefix("panel.")
        .unwrap_or(bind_expr)
        .to_string();
    // Read live value from AppState if search
    let value = if is_search {
        app.borrow().layers_search_query.clone()
    } else {
        value
    };

    // A field that DECLARES `keydown` or `blur` behaviors gets them on the
    // generic route (`run_text_entry_behavior`; WIDGET_EVENTS.md, "Typing in a
    // text field"). The rule is the declaration, never the id: until row 179
    // the Artboards rename field was special-cased here by id. A row's names
    // (`ab`) are in `ctx`. `autofocus: true` is declared in the YAML too.
    let declares_keydown = declares_event(el, "keydown");
    let declares_blur = declares_event(el, "blur");
    let autofocus = el.get("autofocus").and_then(|v| v.as_bool()).unwrap_or(false);
    let app_for_keydown = app.clone();
    let app_for_blur = app.clone();
    let mut revision_keydown = revision;
    let mut revision_blur = revision;
    let el_for_entry_keydown = el.clone();
    let el_for_entry_blur = el.clone();
    let ctx_for_entry_keydown = ctx.clone();
    let ctx_for_entry_blur = ctx.clone();
    let dom_id_keydown = id.clone();
    let dom_id_blur = id.clone();

    rsx! {
        input {
            "aria-label": ax_name.clone(),
            // Identity-coupled key forces remount when the bound
            // value changes externally (e.g. slider drag updates
            // the hex string via the live state map). Without this
            // the input keeps its DOM .value from first render and
            // the displayed text drifts out of sync with state.
            // While the user is actively typing, no state change
            // fires (text inputs commit on Enter/blur, not per
            // keystroke), so the remount only happens on external
            // updates and doesn't interrupt typing.
            //
            // THAT PREMISE IS FALSE FOR A LIVE-COMMIT INPUT, and the
            // Layers search box has violated it since the day it was
            // written -- it has always committed per keystroke, first
            // through a hard-coded id check and now through its
            // declared `event: input`. So its value changed on every
            // character, so its key changed, so Dioxus remounted the
            // node mid-word and the artist lost focus after EVERY
            // LETTER. Typing "bg" meant type b, click, type g.
            //
            // Found by JYH typing in it, 2026-07-30. No test could see
            // it: focus is a DOM property of a wasm-hosted node.
            //
            // For a live-commit input the USER is the source of truth
            // between renders, so there is nothing to force into the
            // DOM and the key must stay stable. The remount-on-external
            // -write behaviour is preserved for every buffered input,
            // which is all the others.
            key: "{dom_key}",
            id: "{id}",
            r#type: "text",
            placeholder: "{placeholder}",
            initial_value: "{value}",
            autofocus: autofocus,
            onkeydown: move |evt: Event<KeyboardData>| {
                if !declares_keydown { return; }
                // `event.key` is the key's name, as the reference spells it
                // ("Enter", "Escape", or the character).
                let key = evt.data().key().to_string();
                let text = field_text(&dom_id_keydown);
                {
                    let mut st = app_for_keydown.borrow_mut();
                    run_text_entry_behavior(&el_for_entry_keydown, &text, Some(&key),
                                            &ctx_for_entry_keydown, &mut st, "keydown");
                }
                revision_keydown += 1;
            },
            onblur: move |_: Event<FocusData>| {
                if !declares_blur { return; }
                let text = field_text(&dom_id_blur);
                {
                    let mut st = app_for_blur.borrow_mut();
                    run_text_entry_behavior(&el_for_entry_blur, &text, None,
                                            &ctx_for_entry_blur, &mut st, "blur");
                }
                revision_blur += 1;
            },
            onchange: move |evt: Event<FormData>| {
                let new_val = evt.value();
                if is_search {
                    // search updates live via oninput below; change event is a no-op
                    return;
                }
                match &bind_target {
                    BindTarget::Dialog(field) => {
                        if let Some(mut ds) = dialog_signal() {
                            ds.set_value(field, serde_json::json!(new_val));
                            dialog_signal.set(Some(ds));
                        }
                        revision += 1;
                    }
                    BindTarget::Panel(field) => {
                        let f = field.clone();
                        let v = new_val.clone();
                        let app = app.clone();
                        let mut revision = revision;
                        spawn(async move {
                            {
                                let mut st = app.borrow_mut();
                                match panel_kind {
                                    Some(PanelKind::Character) => {
                                        set_character_field(&mut st.character_panel, &f, &serde_json::json!(v));
                                        st.character_panel_post_write(&f);
                                        st.apply_character_panel_to_selection(&f);
                                    }
                                    Some(PanelKind::Paragraph) => {
                                        st.sync_paragraph_panel_from_selection();
                                        set_paragraph_field(&mut st.paragraph_panel, &f, &serde_json::json!(v));
                                        st.apply_paragraph_panel_to_selection();
                                    }
                                    Some(PanelKind::Stroke) | None => {
                                        set_stroke_field(&mut st.stroke_panel, &f, &serde_json::json!(v));
                                    }
                                    Some(PanelKind::Color) if f == "hex" => {
                                        // The Color panel's hex input is the only
                                        // text_input in that panel; commit it as
                                        // an active-color write so the canvas, the
                                        // sliders, and the recent-colors list all
                                        // pick up the change. Strip a leading '#'
                                        // (the YAML omits it from the bound value
                                        // but tolerate paste) and bail on invalid
                                        // input to avoid a no-op rebuild.
                                        let trimmed = v.trim().trim_start_matches('#');
                                        if let Some(mut color) = crate::geometry::element::Color::from_hex(trimmed) {
                                            // Web Safe RGB mode: snap each
                                            // channel to the nearest multiple
                                            // of 51 (0/51/102/153/204/255)
                                            // before commit. The sliders are
                                            // already step=51 but the hex
                                            // input is unrestricted, so the
                                            // snap has to happen here.
                                            if st.color_panel_mode == crate::workspace::color_panel_view::ColorMode::WebSafeRgb {
                                                let (r, g, b, _) = color.to_rgba();
                                                let snap = |c: f64| -> f64 {
                                                    super::color_util::web_safe_channel((c * 255.0).round() as u8) as f64 / 255.0
                                                };
                                                color = crate::geometry::element::Color::rgb(
                                                    snap(r), snap(g), snap(b));
                                            }
                                            st.set_active_color(color);
                                        }
                                    }
                                    // Artboards, Layers, Swatches, Properties,
                                    // remaining Color fields: no-op until their
                                    // per-panel state lands.
                                    _ => {}
                                }
                            }
                            // Bump revision AFTER state mutation so the
                            // re-render sees the new state. Bumping
                            // outside the spawn would race with the
                            // async write and the renderer would pick
                            // up the pre-commit values.
                            revision += 1;
                        });
                    }
                    BindTarget::None => {
                        // Row 276: a computed bind's commit/change behavior runs
                        // (the one door). Inert for a field whose behaviors are
                        // keydown/blur only (ap_name_edit, lp_name_edit): those
                        // run from their own handlers, and el_for_commit is Null.
                        computed_bind_door(&el_for_commit, serde_json::json!(new_val), &ctx_snapshot,
                                           dialog_signal, &app, revision);
                    }
                }
            },
            oninput: move |evt: Event<FormData>| {
                // A text input that DECLARES `event: input` commits live; every
                // other one commits on change (Enter / blur), matching the
                // number_input convention. The rule is the widget's own
                // declaration -- not an id check. `is_search` below is the old
                // hard-coded exception, kept only until the tree reads the
                // declared bind (council Q3.1 step 2b); the declared route runs
                // FIRST so the two can be compared live before the bypass goes.
                let v = evt.value();
                if has_input_behavior {
                    // SYNCHRONOUS, and inside the tightest possible borrow.
                    //
                    // The first cut of this ran the behavior inside
                    // `spawn(async move { ... })` while holding
                    // `app.borrow_mut()`, and JYH hit `RefCell already
                    // borrowed` at the canvas act closure (app.rs:576). The
                    // bypass this replaced only ever held a borrow for ONE
                    // STATEMENT (`a.borrow_mut().layers_search_query = v;`), so
                    // running the whole YAML effect+action pipeline under a
                    // borrow -- from a deferred task, whose ordering against
                    // render and canvas work is not the handler's to reason
                    // about -- was a genuinely new shape.
                    //
                    // `build_mouse_event_handler` does exactly this work
                    // (effects + action, under one borrow) synchronously in the
                    // event handler and has been sound in production for
                    // months. Matching the proven shape rather than inventing a
                    // second one.
                    {
                        let mut st = app_for_input.borrow_mut();
                        run_input_behavior(
                            &el_for_input, &field_for_input,
                            &serde_json::Value::String(v.clone()),
                            &ctx_for_input, &mut st, "input");
                    } // borrow ends here, before anything can re-enter
                    revision += 1;
                }
                // (the id-checked write that used to live here is gone --
                // the declared `event: input` behavior above is the only
                // writer now, council Q3.1 stage B)
                let _ = v;
            },
        }
    }
}

/// A dropdown's inline style, then the element's own declared style.
fn select_style(style: &str) -> String {
    format!("max-width:100%;box-sizing:border-box;color:var(--jas-text,#ccc);background-color:var(--jas-pane-bg-dark,#333);border-width:1px; border-style:solid; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);font-size:11px;padding:2px 4px;{style}")
}

/// A number input's inline style (the committing branch), then the element's
/// own declared style. `flex-shrink:0` keeps the declared width in a row whose
/// slider grows; `box-sizing:border-box` makes that width include the border.
fn number_input_style(style: &str) -> String {
    format!("flex-shrink:0;max-width:100%;box-sizing:border-box;color:var(--jas-text,#ccc);background-color:var(--jas-pane-bg-dark,#333);border-width:1px; border-style:solid; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);padding:1px 4px;{style}")
}

fn render_select(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the leaf's accessible name, on the control itself.
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    let style = build_style(el, ctx);
    let options_json = el.get("options").cloned().unwrap_or(serde_json::Value::Null);

    let bind_expr = el.get("bind").and_then(|b| b.get("value")).and_then(|v| v.as_str()).unwrap_or("");
    let current_value = if !bind_expr.is_empty() {
        let result = expr::eval(bind_expr, ctx);
        match result {
            Value::Str(s) => s,
            _ => String::new(),
        }
    } else {
        String::new()
    };

    let disabled = if let Some(dis_expr) = el.get("bind").and_then(|b| b.get("disabled")).and_then(|v| v.as_str()) {
        expr::eval(dis_expr, ctx).to_bool()
    } else {
        false
    };

    let bind_target = classify_bind(bind_expr);
    let mut dialog_signal = rctx.dialog_ctx.0;
    let app = rctx.app.clone();
    let mut revision = rctx.revision;
    let cv = current_value.clone();
    let panel_kind = rctx.panel_kind;
    // The widget's declared commit behaviors (`commit` or `change`), run after
    // the bind write, as `render_combo_box` runs them. The Gradient panel's
    // method select reaches the selection only through its `change`.
    let ctx_snapshot = ctx.clone();
    let el_for_commit = if declares_commit_behavior(el) { el.clone() } else { serde_json::Value::Null };
    let el_for_parse = if matches!(bind_target, BindTarget::Dialog(_)) { el.clone() } else { serde_json::Value::Null };

    rsx! {
        select {
            "aria-label": ax_name.clone(),
            id: "{id}",
            value: "{current_value}",
            disabled: disabled,
            style: "{select_style(&style)}",
            onchange: move |evt: Event<FormData>| {
                let new_val = evt.value();
                match &bind_target {
                    BindTarget::Dialog(field) => {
                        if let Some(mut ds) = dialog_signal() {
                            if let Some(committed) = commit_dialog_input(&el_for_parse, field, &new_val, &mut ds) {
                                // Row 270: then the declared `change` behavior.
                                apply_dialog_behavior(&el_for_commit, &committed, &mut ds, &app);
                                dialog_signal.set(Some(ds));
                            }
                        }
                    }
                    BindTarget::Panel(field) => {
                        let f = field.clone();
                        let v = new_val.clone();
                        let app = app.clone();
                        let ctx_snapshot = ctx_snapshot.clone();
                        let el_for_commit = el_for_commit.clone();
                        let mut revision = revision;
                        spawn(async move {
                            {
                                let mut st = app.borrow_mut();
                                let json_val = serde_json::json!(v);
                                commit_panel_field(&mut st, panel_kind, &f, &json_val);
                                if !el_for_commit.is_null() {
                                    run_input_commit_behavior(&el_for_commit, &f, &json_val, &ctx_snapshot, &mut st);
                                }
                            }
                            // After the write and the behavior, as the combo box does
                            // (LINKHILITE): a bump before the async write repaints stale.
                            revision += 1;
                        });
                        return;
                    }
                    // A computed bind (Artboard Options' Fill): nothing is written
                    // back, but the declared `change` behavior runs (row 270).
                    BindTarget::None => {
                        computed_bind_door(&el_for_commit, serde_json::json!(new_val), &ctx_snapshot,
                                           dialog_signal, &app, revision);
                        return;
                    }
                }
                revision += 1;
            },
            {render_select_options(&options_json, &cv)}
        }
    }
}

/// A `select`'s (or `icon_select`'s) options as `<option>` elements, read by
/// `widget_commit::option_rows` (SCHEMA.md, `options`). An option's `value`
/// attribute is the text the commit parse matches; a bare `separator` is a
/// disabled rule, never a pickable value.
fn render_select_options(options: &serde_json::Value, current_value: &str) -> Element {
    use crate::interpreter::widget_commit::{option_rows, option_text};
    let rows = option_rows(options).unwrap_or_default();
    rsx! {
        for row in rows.iter() {
            if row["kind"] == "separator" {
                option { disabled: true, "────────" }
            } else {
                {
                    let value = option_text(&row["value"]).unwrap_or_default();
                    let label = row["label"].as_str().unwrap_or("").to_string();
                    let selected = value == current_value;
                    rsx! { option { value: "{value}", selected: selected, "{label}" } }
                }
            }
        }
    }
}

/// `icon_select`: an icon-button-sized chooser that visually shows
/// the selected option's `glyph` (a single Unicode marker), with a
/// transparent native `<select>` overlaid for click-to-popup. The
/// OS handles the dropdown rendering, click-outside dismissal, and
/// keyboard nav for free.
///
/// Each option must carry: `value`, `label` (full readable text in
/// the native popup), and `glyph` (the icon-sized character shown
/// when collapsed). Falls back to first non-space char of `label`
/// when `glyph` is missing.
fn render_icon_select(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the leaf's accessible name, on the control itself.
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    let summary = el.get("summary").and_then(|s| s.as_str()).unwrap_or("");
    let style = build_style(el, ctx);
    let options = el.get("options").and_then(|o| o.as_array()).cloned().unwrap_or_default();
    let options_json = el.get("options").cloned().unwrap_or(serde_json::Value::Null);

    let bind_expr = el.get("bind").and_then(|b| b.get("value")).and_then(|v| v.as_str()).unwrap_or("");
    let current_value = if !bind_expr.is_empty() {
        match expr::eval(bind_expr, ctx) {
            Value::Str(s) => s,
            _ => String::new(),
        }
    } else {
        String::new()
    };

    let disabled = if let Some(dis_expr) = el.get("bind").and_then(|b| b.get("disabled")).and_then(|v| v.as_str()) {
        expr::eval(dis_expr, ctx).to_bool()
    } else {
        false
    };

    // Resolve the visible glyph from the currently-selected option.
    let visible_glyph = options.iter()
        .find(|o| o.get("value").and_then(|v| v.as_str()) == Some(current_value.as_str()))
        .and_then(|o| {
            o.get("glyph").and_then(|v| v.as_str()).map(String::from).or_else(|| {
                o.get("label").and_then(|v| v.as_str()).and_then(|l| {
                    l.split_whitespace().next().map(String::from)
                })
            })
        })
        .unwrap_or_else(|| "—".to_string());

    // Optional SVG icon for the button face — when present, it
    // takes precedence over the per-option glyph so the button
    // identity matches the widget's purpose (e.g. para_bullets
    // always renders the "list of bullets" pictogram regardless
    // of which bullet is currently selected).
    let icon_name = el.get("icon").and_then(|i| i.as_str()).unwrap_or("");
    let ws_for_icons = super::workspace::Workspace::load();
    let icon_svg = if !icon_name.is_empty() {
        let icon_from_ctx = ctx.get("icons").and_then(|i| i.get(icon_name));
        let icon_from_ws = ws_for_icons.as_ref().and_then(|ws| ws.icons().get(icon_name));
        if let Some(icon_def) = icon_from_ctx.or(icon_from_ws) {
            let viewbox = icon_def.get("viewbox").and_then(|v| v.as_str()).unwrap_or("0 0 16 16");
            let svg_inner = icon_def.get("svg").and_then(|v| v.as_str()).unwrap_or("");
            format!(r#"<svg viewBox="{viewbox}" width="100%" height="100%" xmlns="http://www.w3.org/2000/svg">{svg_inner}</svg>"#)
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    let bind_target = classify_bind(bind_expr);
    let mut dialog_signal = rctx.dialog_ctx.0;
    let app = rctx.app.clone();
    let mut revision = rctx.revision;
    // Row 276: the one computed-bind door's captures (computed_bind_door).
    let ctx_snapshot = ctx.clone();
    let el_for_commit = if declares_commit_behavior(el) { el.clone() } else { serde_json::Value::Null };
    let el_for_parse = if matches!(bind_target, BindTarget::Dialog(_)) { el.clone() } else { serde_json::Value::Null };
    let cv = current_value.clone();
    let panel_kind = rctx.panel_kind;

    // A fragment absent from the new style is RESTORED by dioxus's style update
    // (row 121), so the off branch states its value. (`cursor:pointer` is in the base style.)
    let dim = if disabled { "opacity:0.4;cursor:not-allowed;" } else { "opacity:1;cursor:pointer;" };
    let select_cursor = if disabled { "not-allowed" } else { "pointer" };

    rsx! {
        div {
            id: "{id}",
            class: "jas-icon-toggle",
            title: "{summary}",
            style: "position:relative;display:inline-flex;align-items:center;justify-content:center;cursor:pointer;user-select:none;border-radius:2px;overflow:hidden;{dim}{style}",
            // Native select FIRST in source order so it sits at the
            // base of the stacking context; visible glyph div on top
            // with pointer-events:none so clicks pass through to the
            // select. The OS then handles the popup natively.
            select {
                "aria-label": ax_name.clone(),
                value: "{current_value}",
                disabled: disabled,
                style: "position:absolute;inset:0;width:100%;height:100%;opacity:0;cursor:{select_cursor};border:none;background:transparent;font-size:11px;",
                onchange: move |evt: Event<FormData>| {
                    let new_val = evt.value();
                    match &bind_target {
                        BindTarget::Dialog(field) => {
                            if let Some(mut ds) = dialog_signal() {
                                if commit_dialog_input(&el_for_parse, field, &new_val, &mut ds).is_some() {
                                    dialog_signal.set(Some(ds));
                                }
                            }
                        }
                        BindTarget::Panel(field) => {
                            let f = field.clone();
                            let v = new_val.clone();
                            let app = app.clone();
                            spawn(async move {
                                let mut st = app.borrow_mut();
                                commit_panel_field(&mut st, panel_kind, &f, &serde_json::json!(v));
                            });
                        }
                        BindTarget::None => {
                            // Row 276: a computed bind's behavior runs (the one door).
                            computed_bind_door(&el_for_commit, serde_json::json!(new_val), &ctx_snapshot,
                                               dialog_signal, &app, revision);
                            return;
                        }
                    }
                    revision += 1;
                },
                {render_select_options(&options_json, &cv)}
            }
            // Visible face sits ABOVE the select; pointer-events:none
            // so clicks reach the select underneath. Two layouts:
            //   - SVG icon present: 14x14 svg + tiny chevron
            //   - Glyph fallback: text glyph + tiny chevron
            // Row 344: the face is decoration. The select carries the name,
            // so a screen reader must not stop on the face's picture.
            div {
                "aria-hidden": "true",
                style: "position:absolute;inset:0;display:flex;align-items:center;justify-content:center;gap:3px;color:var(--jas-text,#ccc);pointer-events:none;line-height:1;",
                if !icon_svg.is_empty() {
                    div {
                        style: "width:16px;height:16px;display:flex;align-items:center;justify-content:center;",
                        dangerous_inner_html: "{icon_svg}",
                    }
                } else {
                    span { style: "font-size:18px;", "{visible_glyph}" }
                }
                span { style: "font-size:9px;opacity:0.65;", "▾" }
            }
        }
    }
}

fn render_combo_box(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the leaf's accessible name, on the control itself.
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    let style = build_style(el, ctx);
    let options_json = el.get("options").cloned().unwrap_or(serde_json::Value::Null);
    let list_id = format!("{id}_opts");

    let bind_expr = el.get("bind").and_then(|b| b.get("value")).and_then(|v| v.as_str()).unwrap_or("");
    let current_value = if !bind_expr.is_empty() {
        let result = expr::eval(bind_expr, ctx);
        match result {
            Value::Str(s) => s,
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        }
    } else {
        String::new()
    };

    let disabled = if let Some(dis_expr) = el.get("bind").and_then(|b| b.get("disabled")).and_then(|v| v.as_str()) {
        expr::eval(dis_expr, ctx).to_bool()
    } else {
        false
    };

    let bind_target = classify_bind(bind_expr);
    let mut dialog_signal = rctx.dialog_ctx.0;
    let app = rctx.app.clone();
    let mut revision = rctx.revision;
    let panel_kind = rctx.panel_kind;
    // Render-time eval context + the widget's declared `event: commit`
    // behavior, snapshotted for the onchange closure. After the native
    // two-way write, run_input_commit_behavior runs these (e.g. the
    // linked arrowhead-scale mirror). No-op unless the combo declares
    // commit behavior.
    let ctx_snapshot = ctx.clone();
    let el_for_commit = if declares_commit_behavior(el) { el.clone() } else { serde_json::Value::Null };
    let el_for_parse = if matches!(bind_target, BindTarget::Dialog(_)) { el.clone() } else { serde_json::Value::Null };

    rsx! {
        span {
            style: "display:inline-flex;{style}",
            input {
                "aria-label": ax_name.clone(),
                // Identity-coupled key: remount whenever the BOUND value
                // changes so an external / mirror write is reflected in
                // the DOM `.value` (an HTML input otherwise stays stuck on
                // the typed text). Without this the linked-scale mirror
                // wrote sp.end=200 but the sibling combo kept showing the
                // stale "100" it had before the edit. Same trick
                // render_number_input / render_length_input use (LINKHILITE).
                key: "{id}-{current_value}",
                id: "{id}",
                r#type: "text",
                list: "{list_id}",
                value: "{current_value}",
                disabled: disabled,
                style: "color:var(--jas-text,#ccc);background-color:var(--jas-pane-bg-dark,#333);border-width:1px; border-style:solid; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);font-size:11px;padding:2px 4px;width:100%",
                onchange: move |evt: Event<FormData>| {
                    let new_val = evt.value();
                    match &bind_target {
                        BindTarget::Dialog(field) => {
                            if let Some(mut ds) = dialog_signal() {
                                if commit_dialog_input(&el_for_parse, field, &new_val, &mut ds).is_some() {
                                    dialog_signal.set(Some(ds));
                                }
                            }
                            revision += 1;
                        }
                        BindTarget::Panel(field) => {
                            let f = field.clone();
                            let v = new_val.clone();
                            let app = app.clone();
                            let ctx_snapshot = ctx_snapshot.clone();
                            let el_for_commit = el_for_commit.clone();
                            let mut revision = revision;
                            spawn(async move {
                                {
                                    let mut st = app.borrow_mut();
                                    // Parse as number when possible (for
                                    // scale percentages, stroke-arrowhead
                                    // preset selections). Named values
                                    // stay as strings (kerning Auto /
                                    // Optical / Metrics).
                                    let json_val = if let Ok(n) = v.parse::<f64>() {
                                        serde_json::json!(n)
                                    } else {
                                        serde_json::json!(v)
                                    };
                                    commit_panel_field(&mut st, panel_kind, &f, &json_val);
                                    // Generic: run the widget's declared
                                    // `event: commit` behavior after the
                                    // native write (e.g. linked scale mirror).
                                    if !el_for_commit.is_null() {
                                        run_input_commit_behavior(
                                            &el_for_commit, &f, &json_val,
                                            &ctx_snapshot, &mut st);
                                    }
                                }
                                // Bump revision AFTER the native write and
                                // the commit-behavior mirror have BOTH
                                // landed, so the dock re-render reads the
                                // fresh, consistent struct (start=200,
                                // end=200, link untouched). The old bump sat
                                // OUTSIDE the spawn and fired synchronously
                                // BEFORE the async mutation — the panel
                                // re-rendered against pre-commit state and
                                // the committed value never repainted
                                // (LINKHILITE). Mirrors number_input /
                                // length_input, whose bump lives in-spawn.
                                revision += 1;
                            });
                        }
                        BindTarget::None => {
                            // A computed bind: no write-back, but the declared
                            // behavior runs (row 268; the one door, row 276).
                            computed_bind_door(&el_for_commit, serde_json::json!(new_val), &ctx_snapshot,
                                               dialog_signal, &app, revision);
                        }
                    }
                },
            }
            datalist {
                id: "{list_id}",
                {render_combo_box_options(&options_json)}
            }
        }
    }
}

/// Row 276: THE door for a commit on a COMPUTED bind (`BindTarget::None`),
/// called by every web renderer that classifies a bind, so none routes only one
/// context (render_select ran the dialog's behavior and dropped the panel's).
/// Inside a dialog the declared behavior runs on the dialog's state
/// (`apply_dialog_behavior`); in a panel it runs on the app
/// (`commit_computed_bind`), deferred as the panel writes are, and the
/// revision then bumps. `el_for_commit` is Null for a widget that declares no
/// commit/change behavior, and then neither path runs anything.
fn computed_bind_door(
    el_for_commit: &serde_json::Value,
    committed: serde_json::Value,
    ctx_snapshot: &serde_json::Value,
    mut dialog_signal: Signal<Option<super::dialog_state::DialogState>>,
    app: &AppHandle,
    mut revision: Signal<u64>,
) {
    if let Some(mut ds) = dialog_signal() {
        apply_dialog_behavior(el_for_commit, &committed, &mut ds, app);
        dialog_signal.set(Some(ds));
        revision += 1;
        return;
    }
    let raw = match &committed {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let app = app.clone();
    let ctx_snapshot = ctx_snapshot.clone();
    let el_for_commit = el_for_commit.clone();
    spawn(async move {
        if !el_for_commit.is_null() {
            let mut st = app.borrow_mut();
            commit_computed_bind(&el_for_commit, &raw, &ctx_snapshot, &mut st);
        }
        revision += 1;
    });
}

/// A commit on a widget whose `bind.value` is a COMPUTED expression (one that
/// names no `panel.`/`dialog.` field, `BindTarget::None`): nothing can be
/// written back, but the widget's declared `commit`/`change` behavior must
/// still run, with `event.value` the committed value. Row 268: the Gradient
/// Location combo's bind became `if panel.selected_midpoint_index >= 0 then …`
/// (row 198) and the web dropped its behavior with the write. A number parses
/// as a number, as the panel arm's does.
fn commit_computed_bind(
    el: &serde_json::Value,
    raw: &str,
    render_ctx: &serde_json::Value,
    st: &mut crate::workspace::app_state::AppState,
) {
    if !declares_commit_behavior(el) {
        return;
    }
    let committed = match raw.parse::<f64>() {
        Ok(n) => serde_json::json!(n),
        Err(_) => match raw {
            "true" => serde_json::json!(true),
            "false" => serde_json::json!(false),
            _ => serde_json::json!(raw),
        },
    };
    run_input_commit_behavior(el, "", &committed, render_ctx, st);
}

/// A `combo_box`'s presets as `<datalist>` entries, read by
/// `widget_commit::option_rows`. A bare number is a preset labelled by its own
/// text (it rendered as an EMPTY entry before, since only a string was read);
/// a divider has no place in a datalist and is left out.
fn render_combo_box_options(options: &serde_json::Value) -> Element {
    use crate::interpreter::widget_commit::{option_rows, option_text};
    let rows: Vec<serde_json::Value> =
        option_rows(options).unwrap_or_default().into_iter().filter(|r| r["kind"] == "option").collect();
    rsx! {
        for row in rows.iter() {
            {
                let value = option_text(&row["value"]).unwrap_or_default();
                let label = row["label"].as_str().unwrap_or("").to_string();
                rsx! { option { value: "{value}", "{label}" } }
            }
        }
    }
}

fn render_toggle(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the leaf's accessible name, on the control itself.
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    let label_text = el.get("label").and_then(|l| l.as_str()).unwrap_or("");
    let summary = el.get("summary").and_then(|s| s.as_str()).unwrap_or("");
    let style = build_style(el, ctx);

    // Accept either bind.value, bind.checked, or a bare-string bind;
    // panels prefer object form with `value`, dialog YAML often uses
    // a bare-string form (`bind: "dialog.x"`).
    let bind_expr = el.get("bind").and_then(|b| b.get("value")).and_then(|v| v.as_str())
        .or_else(|| el.get("bind").and_then(|b| b.get("checked")).and_then(|v| v.as_str()))
        .or_else(|| el.get("bind").and_then(|b| b.as_str()))
        .unwrap_or("");
    let checked = if !bind_expr.is_empty() {
        expr::eval(bind_expr, ctx).to_bool()
    } else {
        false
    };

    let disabled = if let Some(dis_expr) = el.get("bind").and_then(|b| b.get("disabled")).and_then(|v| v.as_str()) {
        expr::eval(dis_expr, ctx).to_bool()
    } else {
        false
    };

    let bind_target = classify_bind(bind_expr);
    let mut dialog_signal = rctx.dialog_ctx.0;
    let app = rctx.app.clone();
    let mut revision = rctx.revision;
    // Row 276: the one computed-bind door's captures (computed_bind_door).
    let ctx_snapshot = ctx.clone();
    let el_for_commit = if declares_commit_behavior(el) { el.clone() } else { serde_json::Value::Null };
    let on_click = build_click_handler(el, &boolean_press_ctx(ctx, checked).into(), rctx);
    let panel_kind = rctx.panel_kind;

    // Optional icon field: when present the toggle renders as a
    // square icon button (matching icon_toggle semantics per
    // CHARACTER.md) instead of a checkbox-plus-label row.
    let icon_name = el.get("icon").and_then(|i| i.as_str()).unwrap_or("");
    let ws_for_icons = super::workspace::Workspace::load();
    let icon_svg = if !icon_name.is_empty() {
        let icon_from_ctx = ctx.get("icons").and_then(|i| i.get(icon_name));
        let icon_from_ws = ws_for_icons.as_ref().and_then(|ws| ws.icons().get(icon_name));
        if let Some(icon_def) = icon_from_ctx.or(icon_from_ws) {
            let viewbox = icon_def.get("viewbox").and_then(|v| v.as_str()).unwrap_or("0 0 16 16");
            let svg_inner = icon_def.get("svg").and_then(|v| v.as_str()).unwrap_or("");
            format!(r#"<svg viewBox="{viewbox}" width="100%" height="100%" xmlns="http://www.w3.org/2000/svg">{svg_inner}</svg>"#)
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    // Unchecked states its colour: a fragment absent from the new style is
    // RESTORED by dioxus's style update (row 120). The YAML `{style}` follows
    // and still wins.
    let bg_style = if checked {
        "background-color:var(--jas-button-checked,#505050);".to_string()
    } else {
        "background-color:transparent;".to_string()
    };
    // A fragment absent from the new style is RESTORED by dioxus's style update
    // (row 121), so the off branch states its value.
    let dim = if disabled { "opacity:0.4;" } else { "opacity:1;" };

    let onclick = move |evt: Event<MouseData>| {
        if disabled { return; }
        if let Some(ref handler) = on_click {
            handler.call(evt);
            return;
        }
        let new_val = !checked;
        match &bind_target {
            BindTarget::Dialog(field) => {
                if let Some(mut ds) = dialog_signal() {
                    ds.set_value(field, serde_json::json!(new_val));
                    // Color-picker "Only Web Colors": when toggled on,
                    // snap the working color to the nearest web-safe
                    // (each RGB channel rounded to multiples of 51).
                    // Use get_value (not ds.state) so the read goes
                    // through the YAML get-lambdas — the stored R/G/B
                    // are init-only and go stale once the user edits
                    // color via the gradient/hue bar/hex.
                    if field == "web_only" && new_val {
                        let snap = |x: i64| -> i64 {
                            let v = ((x as f64) / 51.0).round() * 51.0;
                            v.clamp(0.0, 255.0) as i64
                        };
                        let to_i = |v: serde_json::Value| -> i64 {
                            v.as_i64()
                                .or_else(|| v.as_f64().map(|n| n.round() as i64))
                                .unwrap_or(0)
                        };
                        let cur_r = to_i(ds.get_value("r"));
                        let cur_g = to_i(ds.get_value("g"));
                        let cur_bl = to_i(ds.get_value("bl"));
                        ds.set_value("r", serde_json::json!(snap(cur_r)));
                        ds.set_value("g", serde_json::json!(snap(cur_g)));
                        ds.set_value("bl", serde_json::json!(snap(cur_bl)));
                    }
                    dialog_signal.set(Some(ds));
                }
            }
            BindTarget::Panel(field) => {
                let f = field.clone();
                let app = app.clone();
                let mut rev_signal = revision;
                spawn(async move {
                    {
                        let mut st = app.borrow_mut();
                        match panel_kind {
                            Some(PanelKind::Character) => {
                                set_character_field(&mut st.character_panel, &f, &serde_json::json!(new_val));
                                st.character_panel_post_write(&f);
                                st.apply_character_panel_to_selection(&f);
                            }
                            Some(PanelKind::Paragraph) => {
                                // Sync first so untouched fields hold the
                                // selection's current values, not stale
                                // panel state, before the new field is set
                                // and the whole panel is re-applied.
                                st.sync_paragraph_panel_from_selection();
                                set_paragraph_field(&mut st.paragraph_panel, &f, &serde_json::json!(new_val));
                                st.apply_paragraph_panel_to_selection();
                            }
                            Some(PanelKind::Stroke) | None => {
                                set_stroke_field(&mut st.stroke_panel, &f, &serde_json::json!(new_val));
                            }
                            _ => {}
                        }
                    }
                    // Bump revision *after* the state mutation so the
                    // re-render sees the new panel state. Bumping
                    // synchronously outside spawn fires a render before
                    // the async block runs — first click looks like a
                    // no-op, second click renders the first click's
                    // state.
                    rev_signal += 1;
                });
                return;
            }
            BindTarget::None => {
                // Row 276: a computed bind's change behavior runs (the one door).
                computed_bind_door(&el_for_commit, serde_json::json!(new_val), &ctx_snapshot,
                                   dialog_signal, &app, revision);
                return;
            }
        }
        revision += 1;
    };

    if !icon_svg.is_empty() {
        rsx! {
            div {
                id: "{id}",
                class: "jas-icon-toggle",
                title: "{summary}",
                role: "checkbox",
                "aria-checked": "{checked}",
                "aria-label": ax_name.clone(),
                style: "display:inline-flex;align-items:center;justify-content:center;cursor:pointer;user-select:none;border-radius:2px;{bg_style}{dim}{style}",
                onclick: onclick,
                div {
                    style: "width:100%;height:100%;display:flex;align-items:center;justify-content:center;pointer-events:none;",
                    dangerous_inner_html: "{icon_svg}",
                }
            }
        }
    } else {
        let check_icon = if checked { "\u{2611}" } else { "\u{2610}" };
        rsx! {
            div {
                id: "{id}",
                title: "{summary}",
                role: "checkbox",
                "aria-checked": "{checked}",
                "aria-label": ax_name.clone(),
                style: "display:flex;align-items:center;gap:4px;font-size:11px;color:var(--jas-text,#ccc);cursor:pointer;user-select:none;{dim}{style}",
                onclick: onclick,
                span { style: "font-size:14px;", "{check_icon}" }
                "{label_text}"
            }
        }
    }
}

/// Whether behavior `b` runs: true when it declares no `condition`, else the
/// condition's truth in `ctx` (WIDGET_EVENTS.md, "Committing a value", step
/// 3). The web's value loops dispatch their own behaviors (the input runner,
/// the icon-button group, the reference-point widget), so each reads the
/// condition here: Artboard Options' orientation is guarded by one, and
/// without it pressing the shown orientation swapped it.
fn behavior_condition_holds(b: &serde_json::Value, ctx: &serde_json::Value) -> bool {
    b.get("condition").and_then(|c| c.as_str()).map_or(true, |c| expr::eval(c, ctx).to_bool())
}

/// A dialog widget's declared `commit`/`change` behavior, run as the web's
/// dialog needs it (row 270): its `effects`, and its `action`'s own effects
/// with the action's params evaluated against `event.value`, walked through
/// their `if:` branches. Each `set: { dialog.<field>: <expr> }` comes back as
/// a `(field, value)` write for the live `DialogState` (later effects see the
/// earlier writes); every other effect comes back with the context to run it
/// in, for the AppState runner. The select read the bound value and ran
/// nothing, so Artboard Options' Fill and Size presets did nothing on the web.
pub(crate) fn dialog_behavior_effects(
    el: &serde_json::Value,
    committed: &serde_json::Value,
    dialog: &serde_json::Map<String, serde_json::Value>,
    dialog_params: &serde_json::Map<String, serde_json::Value>,
) -> (Vec<(String, serde_json::Value)>, Vec<(serde_json::Value, serde_json::Value)>) {
    use serde_json::{json, Value};
    let mut dialog = dialog.clone();
    let mut writes = Vec::new();
    let mut rest = Vec::new();
    fn walk(effs: &[Value], param: &Value, dialog: &mut serde_json::Map<String, Value>,
            writes: &mut Vec<(String, Value)>, rest: &mut Vec<(Value, Value)>, event: &Value) {
        for e in effs {
            let ctx = json!({ "dialog": Value::Object(dialog.clone()), "param": param, "event": event });
            if let Some(cond) = e.get("if") {
                let holds = cond.get("condition").and_then(|c| c.as_str())
                    .map_or(false, |c| expr::eval(c, &ctx).to_bool());
                let branch = if holds { cond.get("then") } else { cond.get("else") };
                if let Some(b) = branch.and_then(|b| b.as_array()) {
                    walk(b, param, dialog, writes, rest, event);
                }
            } else if let Some(set) = e.get("set").and_then(|v| v.as_object()) {
                let mut residual = serde_json::Map::new();
                for (k, v) in set {
                    if let Some(field) = k.strip_prefix('$').unwrap_or(k).strip_prefix("dialog.") {
                        let val = match v.as_str() {
                            Some(x) => super::effects::value_to_json(&expr::eval(x, &ctx)),
                            None => v.clone(),
                        };
                        dialog.insert(field.to_string(), val.clone());
                        writes.push((field.to_string(), val));
                    } else {
                        residual.insert(k.clone(), v.clone());
                    }
                }
                if !residual.is_empty() {
                    rest.push((json!({ "set": residual }), ctx));
                }
            } else {
                rest.push((e.clone(), ctx));
            }
        }
    }
    let event = json!({ "value": committed });
    let behaviors = el.get("behavior").and_then(|b| b.as_array()).cloned().unwrap_or_default();
    let ws = crate::interpreter::workspace::Workspace::load();
    for b in behaviors.iter().filter(|b| b.get("event").and_then(|e| e.as_str())
        .is_some_and(|e| crate::interpreter::widget_commit::COMMIT_EVENTS.contains(&e))) {
        let outer = json!({ "dialog": Value::Object(dialog.clone()), "param": dialog_params, "event": event });
        if !behavior_condition_holds(b, &outer) {
            continue;
        }
        if let Some(effs) = b.get("effects").and_then(|e| e.as_array()) {
            walk(effs, &Value::Object(dialog_params.clone()), &mut dialog, &mut writes, &mut rest, &event);
        }
        if let Some(action) = b.get("action").and_then(|a| a.as_str()) {
            let mut resolved = serde_json::Map::new();
            for (k, v) in b.get("params").and_then(|p| p.as_object()).cloned().unwrap_or_default() {
                let val = match v.as_str() {
                    Some(x) => super::effects::value_to_json(&expr::eval(x, &outer)),
                    None => v.clone(),
                };
                resolved.insert(k, val);
            }
            let effs = ws.as_ref().and_then(|w| w.actions().get(action).and_then(|a| a.get("effects"))
                .and_then(|e| e.as_array()).cloned()).unwrap_or_default();
            walk(&effs, &Value::Object(resolved), &mut dialog, &mut writes, &mut rest, &event);
        }
    }
    (writes, rest)
}

/// Apply [`dialog_behavior_effects`] to the open dialog: its `dialog.*`
/// writes to `ds`, every other effect through the AppState runner in its own
/// context. A null `el` (no declared commit behavior) is a no-op.
fn apply_dialog_behavior(
    el: &serde_json::Value,
    committed: &serde_json::Value,
    ds: &mut super::dialog_state::DialogState,
    app: &crate::workspace::app_state::AppHandle,
) {
    if el.is_null() {
        return;
    }
    let params: serde_json::Map<String, serde_json::Value> =
        ds.params.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    let (writes, rest) = dialog_behavior_effects(el, committed, &ds.eval_context(), &params);
    for (f, v) in writes {
        ds.set_value(&f, v);
    }
    if !rest.is_empty() {
        if let Ok(mut st) = app.try_borrow_mut() {
            for (e, ctx) in rest {
                run_yaml_effects(&[e], &ctx, &mut st);
            }
        }
    }
}

/// Commit a web dialog input's raw text into `ds` under `field`, parsed and
/// clamped by `widget_commit::parse_commit` (the shared contract across ports).
/// Returns `Some(committed)` when accepted and written, or `None` when refused
/// (leaving `ds` unchanged).
pub(crate) fn commit_dialog_input(
    el: &serde_json::Value,
    field: &str,
    text: &str,
    ds: &mut super::dialog_state::DialogState,
) -> Option<serde_json::Value> {
    let committed = super::widget_commit::parse_commit(el, text)?;
    ds.set_value(field, committed.clone());
    Some(committed)
}

/// Partition a radio's `on_check` effects into live-dialog writes and
/// residual effects.
///
/// `set: { dialog.<field>: <expr> }` pairs are pulled out and returned as
/// `(field, evaluated_value)` so the caller can route them straight to the
/// live `DialogState` (the same path every dialog widget uses). The dialog
/// values are expression STRINGS ("true"/"false") and are evaluated here
/// against `ctx`. Every other effect (and any non-`dialog.` keys inside a
/// `set:` map) is returned verbatim in the second vec to run through the
/// normal AppState effect runner. Mirrors the dialog arm of
/// `effects.rs::set_by_scoped_target` for the live Dioxus dialog signal.
fn partition_on_check_effects(
    on_check: &[serde_json::Value],
    ctx: &serde_json::Value,
) -> (Vec<(String, serde_json::Value)>, Vec<serde_json::Value>) {
    let mut dialog_writes: Vec<(String, serde_json::Value)> = Vec::new();
    let mut other_effects: Vec<serde_json::Value> = Vec::new();
    for effect in on_check {
        if let Some(set_map) = effect.get("set").and_then(|v| v.as_object()) {
            let mut residual_set = serde_json::Map::new();
            for (k, v) in set_map {
                let target = k.strip_prefix('$').unwrap_or(k);
                if let Some(field) = target.strip_prefix("dialog.") {
                    let val = if let Some(s) = v.as_str() {
                        super::effects::value_to_json(&expr::eval(s, ctx))
                    } else {
                        v.clone()
                    };
                    dialog_writes.push((field.to_string(), val));
                } else {
                    residual_set.insert(k.clone(), v.clone());
                }
            }
            if !residual_set.is_empty() {
                other_effects.push(serde_json::json!({ "set": residual_set }));
            }
        } else {
            other_effects.push(effect.clone());
        }
    }
    (dialog_writes, other_effects)
}

/// Render a single radio button: a circular indicator filled when
/// `bind.checked` is truthy, followed by a label. Clicking (when not
/// disabled) runs the element's `on_check` effects — a standard effects
/// list, e.g. `[{ set: { dialog.uniform: "true" } }]`. The Scale / Shear
/// option dialogs use it for the Uniform / Non-Uniform mode selector
/// (the Python/Swift/OCaml renderers match it).
///
/// The circular indicator reuses the native `<input type="radio">` (as
/// `render_radio_group` does) so the filled / hollow state is the browser's
/// radio glyph driven by the evaluated `bind.checked` expression. Clicking
/// the row routes any `set: { dialog.<field> }` directly to the live dialog
/// state (`DialogState::set_value`) — the same path every dialog widget
/// uses — and runs any remaining effects through the AppState effect runner.
/// `bind.disabled` (when truthy) suppresses the click and dims the row.
fn render_radio(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the leaf's accessible name, on the control itself.
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    let label = el.get("label").and_then(|l| l.as_str()).unwrap_or("").to_string();

    let checked_expr = el.get("bind").and_then(|b| b.get("checked")).and_then(|v| v.as_str()).unwrap_or("");
    let checked = if checked_expr.is_empty() {
        false
    } else {
        expr::eval(checked_expr, ctx).to_bool()
    };
    let checked_attr = if checked { "true" } else { "false" };

    let disabled = el.get("bind")
        .and_then(|b| b.get("disabled"))
        .and_then(|v| v.as_str())
        .map(|e| expr::eval(e, ctx).to_bool())
        .unwrap_or(false);

    // on_check is a standard effects list. Snapshot it for the click handler.
    let on_check: Vec<serde_json::Value> = el.get("on_check")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut dialog_signal = rctx.dialog_ctx.0;
    let app = rctx.app.clone();
    let mut revision = rctx.revision;
    let ctx_snapshot = ctx.clone();
    let extra_style = build_style(el, ctx);

    // A fragment absent from the new style is RESTORED by dioxus's style update
    // (row 121), so the off branch states its value.
    let dim = if disabled { "opacity:0.4;" } else { "opacity:1;" };
    let cursor = if disabled { "default" } else { "pointer" };

    let onclick = move |_evt: Event<MouseData>| {
        if disabled { return; }
        if on_check.is_empty() { return; }
        let on_check = on_check.clone();
        let ctx_snap = ctx_snapshot.clone();
        let app = app.clone();
        spawn(async move {
            // Partition each `set:` map into dialog-scoped writes (routed to
            // the live DialogState) and everything else (routed through the
            // AppState effect runner). on_check values are expression STRINGS
            // ("true"/"false"), evaluated by the helper just like every other
            // set value.
            let (dialog_writes, other_effects) =
                partition_on_check_effects(&on_check, &ctx_snap);

            // Apply dialog-scoped writes to the live dialog state.
            if !dialog_writes.is_empty() {
                if let Some(mut ds) = dialog_signal() {
                    for (field, val) in &dialog_writes {
                        ds.set_value(field, val.clone());
                    }
                    dialog_signal.set(Some(ds));
                }
            }

            // Run any remaining (non-dialog) effects through the unified runner.
            if !other_effects.is_empty() {
                let mut st = app.borrow_mut();
                run_yaml_effects(&other_effects, &ctx_snap, &mut st);
            }

            revision += 1;
        });
    };

    rsx! {
        label {
            id: "{id}",
            style: "display:inline-flex;align-items:center;gap:6px;margin:0;cursor:{cursor};{dim}{extra_style}",
            onclick: onclick,
            input {
                "aria-label": ax_name.clone(),
                r#type: "radio",
                checked: "{checked_attr}",
                disabled: disabled,
                // The wrapping label drives the click; keep the native glyph
                // purely presentational so the row click is the single source.
                style: "pointer-events:none;margin:0;",
            }
            if !label.is_empty() {
                span { style: "color:var(--jas-text,#ccc);", "{label}" }
            }
        }
    }
}

/// Render a group of radio buttons sharing a single bound value.
///
/// Each entry in `options` is `{id, label}`; when `option.id` equals the
/// current bind value the radio is checked. Click sets the bind to the
/// option's id. The Color Picker uses one option per row to select
/// which channel maps to the colorbar axis (see workspace YAML
/// `radio_field_row` template + `color_picker` dialog).
fn render_radio_group(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the group's accessible name, and each option's (its label, or
    // the group's when that is empty).
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    let bind_expr = el.get("bind").and_then(|b| b.as_str()).unwrap_or("");
    let current = match expr::eval(bind_expr, ctx) {
        Value::Str(s) => s,
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    };

    let options: Vec<(String, String)> = el.get("options")
        .and_then(|o| o.as_array())
        .map(|arr| arr.iter().map(|opt| {
            let oid = opt.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let lbl = opt.get("label").and_then(|v| v.as_str()).unwrap_or("").to_string();
            (oid, lbl)
        }).collect())
        .unwrap_or_default();

    let bind_target = classify_bind(bind_expr);
    let mut dialog_signal = rctx.dialog_ctx.0;
    let app = rctx.app.clone();
    let mut revision = rctx.revision;

    let group_name = if bind_expr.is_empty() { id.clone() } else { bind_expr.to_string() };

    let _ = app;
    let radios: Vec<Element> = options.into_iter().map(|(oid, label)| {
        let checked = oid == current;
        let checked_attr = if checked { "true" } else { "false" };
        let input_id = format!("{}_{}", id, oid);
        let oid_for_click = oid.clone();
        let bind_target = bind_target.clone();
        let group = group_name.clone();
        let option_name = crate::interpreter::foreach::option_ax_name(&label, ax_name.as_deref());
        rsx! {
            label {
                style: "display:inline-flex;align-items:center;gap:4px;margin:0;cursor:pointer;",
                input {
                    r#type: "radio",
                    name: "{group}",
                    "aria-label": option_name,
                    id: "{input_id}",
                    value: "{oid}",
                    checked: "{checked_attr}",
                    onchange: move |_| {
                        let oid = oid_for_click.clone();
                        if let BindTarget::Dialog(field) = &bind_target {
                            if let Some(mut ds) = dialog_signal() {
                                ds.set_value(field, serde_json::json!(oid));
                                dialog_signal.set(Some(ds));
                            }
                        }
                        revision += 1;
                    },
                }
                if !label.is_empty() {
                    span { "{label}" }
                }
            }
        }
    }).collect();

    let extra_style = build_style(el, ctx);
    rsx! {
        span {
            id: "{id}",
            role: "radiogroup",
            "aria-label": ax_name,
            style: "display:inline-flex;gap:6px;align-items:center;{extra_style}",
            for r in radios {
                {r}
            }
        }
    }
}

/// Does a NULL from this colour bind mean "explicitly no paint", or "no
/// such entry"?
///
/// The value cannot tell them apart, and they must render differently:
/// `state.fill_color` is null because the user set the attribute to None
/// (draw the red-diagonal indicator), while `active_document.recent_colors.3` is null
/// because that slot has never been filled (draw a hollow placeholder). So
/// decide from the bind's own DECLARATION instead: a global `state.<key>`
/// read whose `workspace/state.yaml` schema entry is a NULLABLE COLOUR
/// carries the "none" meaning; every other bind keeps the placeholder.
///
/// Before CPTRIAGE the distinction rode on an empty-string sentinel that
/// only one of the two producers emitted, which is how the Color panel's
/// None controls came to change state and paint nothing.
fn null_color_means_none(bind_expr: &str) -> bool {
    let key = bind_expr.strip_prefix("state.").unwrap_or(bind_expr);
    super::schema::get_entry(key).is_some_and(|e| {
        e.nullable && matches!(e.field_type, super::schema::FieldType::Color)
    })
}

/// The colour a swatch's `bind.color` resolves to, and whether "no colour"
/// means an EXPLICIT none.
///
/// Returns `(colour, explicit_none)`. `explicit_none = true` is the
/// "intentionally no paint" case — the red-diagonal indicator — as distinct
/// from "missing bind / unset slot", which also has no colour but renders as a
/// hollow PLACEHOLDER. Two producers encode the intentional case: an empty
/// string (a dialog's hex field cleared), and a NULL from a bind that declares
/// a nullable state colour (`null_color_means_none`).
///
/// Bare hex strings without a leading '#' (recent_colors stores them that way)
/// get one prepended. `"#dialog.hex"` means `"#" + eval("dialog.hex")`.
///
/// Pulled out of `render_color_swatch` so the decision is reachable without a
/// DOM: `color_panel_content` is Path-B-excluded, so no widget_tree golden sees
/// this widget, and the render half of the COLORTIERS work was pinned by
/// NOTHING — reverting the whole `explicit_none` plumbing left every test, every
/// golden and every gui_drive check green. Mirrored in JasSwift by
/// `swatchColorBind`.
pub(crate) fn swatch_color_bind(
    el: &serde_json::Value,
    ctx: &serde_json::Value,
) -> (String, bool) {
    let Some(bind_color) = el.get("bind").and_then(|b| b.get("color")).and_then(|v| v.as_str())
    else { return (String::new(), false) };
    // Handle "#expr" pattern: "#dialog.hex" means "#" + eval("dialog.hex")
    let hash_prefixed = bind_color.starts_with('#') && bind_color.contains('.');
    let inner = if hash_prefixed { &bind_color[1..] } else { bind_color };
    match expr::eval(inner, ctx) {
        Value::Color(c) => (c, false),
        Value::Str(s) if s.starts_with('#') && !hash_prefixed => (s, false),
        Value::Str(s) if !s.is_empty() => (format!("#{s}"), false),
        Value::Str(_) => (String::new(), true),
        Value::Null => (String::new(), null_color_means_none(inner)),
        _ => (String::new(), false),
    }
}

/// The colour a swatch PAINTS, given `swatch_color_bind`'s answer.
///
/// An explicit none paints WHITE so the red diagonal reads against a clean
/// background (the same substitution the native JasSwift squares make); an
/// unresolved bind paints nothing; anything else paints its colour. The hollow
/// ("stroke") swatch runs its RING through this same function, which is why a
/// no-stroke ring is a white ring with a diagonal rather than an invisible one.
pub(crate) fn swatch_face_color<'a>(color: &'a str, explicit_none: bool) -> &'a str {
    if explicit_none {
        "#fff"
    } else if color.is_empty() {
        "transparent"
    } else {
        color
    }
}

/// Which of the three borders a swatch draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SwatchBorder {
    /// In `bind.selected_in`'s list: a 2px accent outline.
    Selected,
    /// No colour and no explicit none — an EMPTY SLOT (an unfilled
    /// recent-colours tile). Dashed, the standard placeholder affordance.
    Placeholder,
    /// A real swatch: a colour, or an explicit none (which is a real answer
    /// about the paint, drawn as a white face with a red diagonal — not an
    /// empty slot). JasSwift drew the solid border here while this port drew
    /// the PLACEHOLDER's dashed one, because it decided from `color.is_empty()`
    /// alone and an explicit none has no colour string (COLORTIERS repair).
    Solid,
}

/// The red-diagonal "no paint" indicator: bottom-left to top-right, red, 8% of
/// the box (`stroke-width: 8` in a `0 0 100 100` viewBox). JasSwift's
/// `noneDiagonal` draws the same line at `max(1, size * 0.08)` — pinned on both
/// sides so the indicator cannot drift apart.
pub(crate) const NONE_DIAG_SVG: &str = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 100 100' preserveAspectRatio='none' style='position:absolute;top:0;left:0;width:100%;height:100%;pointer-events:none;'><line x1='0' y1='100' x2='100' y2='0' stroke='red' stroke-width='8'/></svg>";

/// The inline style a swatch tile carries, from the decisions above.
///
/// Hoisted out of the rsx so the WIRING is testable, not just the decisions: it
/// is what turns "explicit none" into a white face and a solid border, and what
/// turns "empty slot" into a transparent face and a dashed one. A hollow
/// ("stroke") swatch spends its colour on a 6px RING around a transparent
/// centre instead, which is why a no-stroke ring is a white ring with the
/// diagonal across it rather than an invisible one.
pub(crate) fn swatch_style(
    size: u64, face: &str, border: SwatchBorder, hollow: bool,
    z_style: &str, extra_style: &str,
) -> String {
    if hollow {
        longhand_var_shorthands(&format!("width:{size}px;height:{size}px;background:transparent;\
                 border:6px solid {face};cursor:pointer;box-sizing:border-box;\
                 position:relative;{z_style}{extra_style}"))
    } else {
        let border = border.css();
        // `border` (and `face`) may be a var() value: longhands, row 120.
        longhand_var_shorthands(&format!("width:{size}px;height:{size}px;background:{face};\
                 border:{border};cursor:pointer;box-sizing:border-box;\
                 position:relative;{z_style}{extra_style}"))
    }
}

pub(crate) fn swatch_border(color: &str, explicit_none: bool, selected: bool) -> SwatchBorder {
    if selected {
        SwatchBorder::Selected
    } else if color.is_empty() && !explicit_none {
        SwatchBorder::Placeholder
    } else {
        SwatchBorder::Solid
    }
}

impl SwatchBorder {
    pub(crate) fn css(self) -> &'static str {
        match self {
            // 2px macOS-system-blue (#007aff), matching JasSwift's
            // `SwiftUI.Color.accentColor` (#007aff on macOS in both light and
            // dark mode), so the selection reads the same in both ports.
            SwatchBorder::Selected => "2px solid #007aff",
            SwatchBorder::Placeholder => "1px dashed var(--jas-border,#555)",
            SwatchBorder::Solid => "1px solid var(--jas-border,#666)",
        }
    }
}

/// A swatch's side in pixels: its named size (B.9, `panel_layout::named_size`,
/// as a library's swatches say it), else its `style.size` (the recent colours
/// and the other fixed swatches), else 16.
fn swatch_px(el: &serde_json::Value, ctx: &serde_json::Value) -> u64 {
    super::panel_layout::named_size(el, ctx)
        .map(|n| n as u64)
        .or_else(|| el.get("style")?.get("size")?.as_u64())
        .unwrap_or(16)
}

/// A gradient tile's side in pixels: its named size (B.9), else large.
fn gradient_tile_px(el: &serde_json::Value, ctx: &serde_json::Value) -> i64 {
    super::panel_layout::named_size(el, ctx).unwrap_or(64)
}

fn render_color_swatch(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the leaf's accessible name, on its root (a `div` needs a role,
    // or ARIA drops the name).
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    let size = swatch_px(el, ctx);

    // The colour and the "is this an explicit none" answer, decided by
    // `swatch_color_bind` — pulled out so it is testable without a DOM (this
    // widget's panel is Path-B-excluded, so no widget_tree golden sees it).
    let (color, explicit_none) = swatch_color_bind(el, ctx);
    // hollow may be a static attribute OR a bind expression. The Color
    // panel's stroke swatch uses bind.hollow = "not state.fill_on_top"
    // so the active swatch renders as a solid filled square (visually
    // dominating the inactive one) and the inactive renders as the
    // standard hollow ring.
    let hollow = el.get("bind")
        .and_then(|b| b.get("hollow"))
        .and_then(|v| v.as_str())
        .map(|expr| expr::eval(expr, ctx).to_bool())
        .unwrap_or_else(|| el.get("hollow").and_then(|h| h.as_bool()).unwrap_or(false));

    // Build positioning from style (handles position: {x, y} → absolute)
    let extra_style = build_style(el, ctx);

    // Evaluate bind.z_index for dynamic z-ordering (fill/stroke swap)
    let z_style = el.get("bind")
        .and_then(|b| b.get("z_index"))
        .and_then(|v| v.as_str())
        .map(|expr| {
            let result = expr::eval(expr, ctx);
            match result {
                Value::Number(n) => format!("z-index:{};", n as i64),
                _ => String::new(),
            }
        })
        .unwrap_or_default();

    // bind.selected_in: <list-expr> — when present, the renderer
    // evaluates both the list and the widget's per-item identity (read
    // from the click behavior's first `select.target` so authors don't
    // have to repeat it). If the identity is in the list, draw a 2px
    // accent outline. Falls back to the regular border otherwise.
    // Shared with the brush-tile container via `eval_selected_in`.
    let selected = eval_selected_in(el, ctx);

    // The three border kinds — selected / empty-slot placeholder / real swatch
    // — decided by `swatch_border`. An EXPLICIT none is a real swatch (a white
    // face with a red diagonal), not an empty slot, so it takes the solid
    // border; this used to key off `color.is_empty()` alone, which is true for
    // an explicit none too, so a no-paint swatch wore the placeholder's dashed
    // border here and a solid one in JasSwift (COLORTIERS repair).
    let border = swatch_border(&color, explicit_none, selected);

    // Diagonal "no fill" indicator only when the bind explicitly resolved to
    // "no paint". Empty / unbound recent slots stay as plain placeholders.
    let is_none = explicit_none;
    // A no-paint swatch's FACE is white so the red diagonal reads against a
    // clean background (the same substitution JasSwift's native FillStroke
    // squares and the reference ports make). Without it the swatch was a
    // transparent rectangle that just inherited the toolbar bg.
    let face = swatch_face_color(&color, explicit_none);
    let style = swatch_style(size, face, border, hollow, &z_style, &extra_style);

    let on_click = build_click_handler(el, ctx, rctx);
    let on_dblclick = build_dblclick_handler(el, ctx, rctx);

    // The diagonal goes in via dangerous_inner_html: Dioxus rsx! emits SVG tags
    // into the HTML namespace by default and the browser would ignore them.
    rsx! {
        div {
            id: "{id}",
            role: "img",
            "aria-label": ax_name.clone(),
            class: "jas-swatch-tile",
            style: "{style}",
            onclick: move |evt| { if let Some(ref h) = on_click { h.call(evt); } },
            ondoubleclick: move |evt| { if let Some(ref h) = on_dblclick { h.call(evt); } },
            if is_none {
                div {
                    style: "position:absolute;top:0;left:0;width:100%;height:100%;pointer-events:none;",
                    dangerous_inner_html: "{NONE_DIAG_SVG}",
                }
            }
        }
    }
}

/// A tile's `bind.selected_in` outline. The law lives in the un-gated
/// [`super::tile_selection`], which the engine's panel plan shares.
fn eval_selected_in(el: &serde_json::Value, ctx: &serde_json::Value) -> bool {
    super::tile_selection::selected_in(el, ctx)
}

/// Evaluate a bind expression and parse its result back to a JSON value.
///
/// The expression language serializes objects (like a gradient value) to a
/// JSON string via `Value::Str`. This helper reverses that so widget code
/// can read structured fields back out.
fn eval_bind_object(expr: &str, ctx: &serde_json::Value) -> Option<serde_json::Value> {
    let v = expr::eval(expr, ctx);
    match v {
        Value::Str(s) => serde_json::from_str::<serde_json::Value>(&s).ok(),
        Value::List(items) => Some(serde_json::Value::Array(items)),
        _ => None,
    }
}

/// Build a CSS background from a gradient JSON value.
fn gradient_css_background(gradient: &serde_json::Value) -> Option<String> {
    let stops = gradient.get("stops")?.as_array()?;
    if stops.len() < 2 {
        return None;
    }
    let mut stop_strs = Vec::new();
    for s in stops {
        let color = s.get("color").and_then(|v| v.as_str()).unwrap_or("#000000");
        let loc = s.get("location").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let opacity = s.get("opacity").and_then(|v| v.as_f64()).unwrap_or(100.0);
        let color_css = if opacity < 100.0 && color.starts_with('#') && color.len() == 7 {
            let r = u8::from_str_radix(&color[1..3], 16).unwrap_or(0);
            let g = u8::from_str_radix(&color[3..5], 16).unwrap_or(0);
            let b = u8::from_str_radix(&color[5..7], 16).unwrap_or(0);
            format!("rgba({},{},{},{:.3})", r, g, b, opacity / 100.0)
        } else {
            color.to_string()
        };
        stop_strs.push(format!("{} {}%", color_css, loc));
    }
    let gtype = gradient.get("type").and_then(|v| v.as_str()).unwrap_or("linear");
    if gtype == "radial" {
        Some(format!("radial-gradient(circle, {})", stop_strs.join(", ")))
    } else {
        let angle = gradient.get("angle").and_then(|v| v.as_f64()).unwrap_or(0.0);
        // Our angle convention: 0 = horizontal (to-right). CSS linear-gradient
        // angle: 0deg is bottom-to-top, 90deg is left-to-right. So CSS angle =
        // 90 - angle.
        let css_angle = ((90.0 - angle).rem_euclid(360.0)) as i64;
        Some(format!("linear-gradient({}deg, {})", css_angle, stop_strs.join(", ")))
    }
}

/// gradient_tile — clickable gradient preview; click fires the behavior list.
fn render_gradient_tile(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the leaf's accessible name, on its root (a `div` needs a role,
    // or ARIA drops the name).
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    let sz = gradient_tile_px(el, ctx);

    let gradient_expr = el.get("bind")
        .and_then(|b| b.get("gradient"))
        .and_then(|v| v.as_str());
    let bg = gradient_expr
        .and_then(|e| eval_bind_object(e, ctx))
        .and_then(|g| gradient_css_background(&g))
        .unwrap_or_else(|| "#888".to_string());

    let on_click = build_click_handler(el, ctx, rctx);

    let data_bind = gradient_expr.map(|s| s.to_string()).unwrap_or_default();

    rsx! {
        div {
            id: "{id}",
            role: "img",
            "aria-label": ax_name.clone(),
            class: "jas-gradient-tile",
            "data-type": "gradient-tile",
            "data-bind-gradient": "{data_bind}",
            style: "width:{sz}px;height:{sz}px;background:{bg};border-width:1px; border-style:solid; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);box-sizing:border-box;cursor:pointer;",
            onclick: move |evt| { if let Some(ref h) = on_click { h.call(evt); } },
        }
    }
}

/// The slider bar's centre line, in pixels from the widget's top: the bar
/// is drawn at `top:14px; height:16px` (below). A pointer's `dy` is measured
/// from it (GRADIENT.md: a stop released more than 20 px off the bar deletes).
const SLIDER_BAR_CENTRE_PX: f64 = 22.0;

/// A pointer at client `(x, y)` over a slider whose box is at client
/// `(left, top)` and `width` wide, as the law's raw parameters: the location
/// in percent along the bar (not clamped: the law clamps a drag, and refuses
/// an add outside [0, 100]) and `dy` from the bar's centre line.
fn slider_point(x: f64, y: f64, left: f64, top: f64, width: f64) -> (f64, f64) {
    let location = if width > 0.0 { (x - left) / width * 100.0 } else { 0.0 };
    (location, y - (top + SLIDER_BAR_CENTRE_PX))
}

/// The slider bar's top edge, in pixels from the widget's top: the band
/// above it is where the midpoint diamonds sit and take a press.
const SLIDER_BAR_TOP_PX: f64 = 14.0;

/// A midpoint diamond's press target, in pixels across: a stop marker's
/// width. The diamond is drawn 10 px rotated, and GRADIENT.md lets its target
/// be larger than its drawing.
const SLIDER_MIDPOINT_TARGET_PX: f64 = 14.0;

/// The midpoint diamond a press at widget-local `(x, y)` takes, given each
/// diamond's location in percent along a `width`-px bar: the nearest one
/// within half the target, in the band above the bar; `None` elsewhere, and
/// the first on an exact tie. Mirrors the Windows shell's `MidpointAt`.
fn slider_midpoint_at(x: f64, y: f64, width: f64, midpoints: &[f64]) -> Option<usize> {
    if width <= 0.0 || !(0.0..SLIDER_BAR_TOP_PX).contains(&y) {
        return None;
    }
    let mut best = None;
    let mut best_distance = SLIDER_MIDPOINT_TARGET_PX / 2.0;
    for (i, m) in midpoints.iter().enumerate() {
        let distance = (x - m / 100.0 * width).abs();
        if distance < best_distance || (best.is_none() && distance == best_distance) {
            (best, best_distance) = (Some(i), distance);
        }
    }
    best
}

/// A key on a focused slider, in GRADIENT.md's keyboard table's names; `None`
/// for a key the table does not name.
fn slider_key(key: &str) -> Option<&'static str> {
    match key {
        "ArrowLeft" => Some("Left"),
        "ArrowRight" => Some("Right"),
        "Home" => Some("Home"),
        "End" => Some("End"),
        "Delete" => Some("Delete"),
        "Backspace" => Some("Backspace"),
        _ => None,
    }
}

/// Send one slider gesture to the app and redraw.
fn slider_send(app: &AppHandle, revision: Signal<u64>, gesture: &'static str, params: serde_json::Value) {
    let app = app.clone();
    let mut revision = revision;
    spawn(async move {
        let _ = app.borrow_mut().gradient_slider_gesture(gesture, &params);
        revision += 1;
    });
}

/// The slider's box in client pixels: `(left, top, width)`.
fn slider_box(dom_id: &str) -> (f64, f64, f64) {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id(dom_id))
            .map(|el| {
                let r = el.get_bounding_client_rect();
                (r.left(), r.top(), r.width())
            })
            .unwrap_or((0.0, 0.0, 0.0))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = dom_id;
        (0.0, 0.0, 0.0)
    }
}

/// Capture the pointer on the element with DOM id `dom_id`, so a drag that
/// leaves it keeps reporting to it until its release: the slider's drag off
/// its 44 px widget, and the canvas's drag over a pane's edge handle
/// (`workspace/app.rs`).
pub(crate) fn capture_pointer_on(dom_id: &str, pointer_id: i32) {
    #[cfg(target_arch = "wasm32")]
    if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(dom_id)) {
        let _ = el.set_pointer_capture(pointer_id);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = (dom_id, pointer_id);
}

/// gradient_slider — 1-D color-stops editor.
///
/// Phase 0 scope: renders the bar + stop markers + midpoint markers with
/// click / dblclick handlers. Full pointer drag state machine (drag, drag
/// past neighbor, drag-off-bar delete) is deferred to Phase 5 when the
/// action pipeline is wired. Keyboard handlers are similarly deferred.
fn render_gradient_slider(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the leaf's accessible name, on its root (a `div` needs a role,
    // or ARIA drops the name).
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    let stops_expr = el.get("bind").and_then(|b| b.get("stops")).and_then(|v| v.as_str());
    let sel_stop_expr = el.get("bind").and_then(|b| b.get("selected_stop_index")).and_then(|v| v.as_str());
    let sel_mid_expr = el.get("bind").and_then(|b| b.get("selected_midpoint_index")).and_then(|v| v.as_str());

    let stops = stops_expr.and_then(|e| eval_bind_object(e, ctx));
    let stops_arr: Vec<serde_json::Value> = stops
        .as_ref()
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let sel_stop: i64 = sel_stop_expr
        .map(|e| match expr::eval(e, ctx) { Value::Number(n) => n as i64, _ => -1 })
        .unwrap_or(-1);
    let sel_mid: i64 = sel_mid_expr
        .map(|e| match expr::eval(e, ctx) { Value::Number(n) => n as i64, _ => -1 })
        .unwrap_or(-1);

    // Build a linear preview of the stops for the bar background.
    let bar_bg = if stops_arr.len() >= 2 {
        let preview = serde_json::json!({
            "type": "linear",
            "angle": 0,
            "stops": stops_arr.clone(),
        });
        gradient_css_background(&preview).unwrap_or_else(|| "#888".to_string())
    } else {
        "#888".to_string()
    };

    let on_click = build_click_handler(el, ctx, rctx);

    // The pointer and keys (WIDGET_EVENTS.md §The stops kind): each gesture
    // goes to the app with its raw parameters, and the slider law applies it
    // (`AppState::gradient_slider_gesture`). A drag reports against the
    // widget's own box, and the pointer is captured at the press so a drag
    // off the bar still reports.
    let app = rctx.app.clone();
    let revision = rctx.revision;
    let held = |app: &AppHandle| app.borrow().gradient_panel.press.get("kind")
        .and_then(|k| k.as_str()).map(str::to_string);
    let (app_bar, dom_bar) = (app.clone(), id.clone());
    let on_bar_down = move |evt: Event<PointerData>| {
        let c = evt.data().client_coordinates();
        let (left, top, width) = slider_box(&dom_bar);
        let (location, _) = slider_point(c.x, c.y, left, top, width);
        slider_send(&app_bar, revision, "add", serde_json::json!({"location": location}));
    };
    let (app_move, dom_move) = (app.clone(), id.clone());
    let on_move = move |evt: Event<PointerData>| {
        if !evt.data().held_buttons().contains(dioxus::html::input_data::MouseButton::Primary) {
            return;
        }
        let c = evt.data().client_coordinates();
        let (left, top, width) = slider_box(&dom_move);
        let (location, dy) = slider_point(c.x, c.y, left, top, width);
        match held(&app_move).as_deref() {
            Some("stop") => slider_send(&app_move, revision, "drag", serde_json::json!({"location": location, "dy": dy})),
            Some("midpoint") => slider_send(&app_move, revision, "drag_midpoint", serde_json::json!({"location": location})),
            _ => {}
        }
    };
    let (app_up, dom_up) = (app.clone(), id.clone());
    let on_up = move |evt: Event<PointerData>| {
        let c = evt.data().client_coordinates();
        let (left, top, width) = slider_box(&dom_up);
        let (location, dy) = slider_point(c.x, c.y, left, top, width);
        match held(&app_up).as_deref() {
            Some("stop") => slider_send(&app_up, revision, "release", serde_json::json!({"location": location, "dy": dy})),
            Some("midpoint") => slider_send(&app_up, revision, "release_midpoint", serde_json::json!({"location": location})),
            _ => {}
        }
    };
    let app_key = app.clone();
    let on_key = move |evt: Event<KeyboardData>| {
        let Some(key) = slider_key(&evt.data().key().to_string()) else { return };
        evt.prevent_default();
        let shift = evt.data().modifiers().shift();
        slider_send(&app_key, revision, "key", serde_json::json!({"key": key, "shift": shift}));
    };

    let stops_bind = stops_expr.map(|s| s.to_string()).unwrap_or_default();
    let sel_stop_bind = sel_stop_expr.map(|s| s.to_string()).unwrap_or_default();
    let sel_mid_bind = sel_mid_expr.map(|s| s.to_string()).unwrap_or_default();

    // Build midpoint and stop markers as Element lists so the rsx! macro can
    // splice them in.
    // The diamonds are drawn only; the band above the bar takes their press
    // (`slider_midpoint_at`), so a press near a diamond need not land on it.
    let midpoints: Vec<f64> = (0..stops_arr.len().saturating_sub(1)).map(|i| {
        let left = stops_arr[i].get("location").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let right = stops_arr[i + 1].get("location").and_then(|v| v.as_f64()).unwrap_or(100.0);
        let pct = stops_arr[i].get("midpoint_to_next").and_then(|v| v.as_f64()).unwrap_or(50.0);
        left + (right - left) * (pct / 100.0)
    }).collect();
    let mut midpoint_markers: Vec<Element> = Vec::new();
    for (i, mid_loc) in midpoints.iter().enumerate() {
        let sel_class = if sel_mid == i as i64 { " jas-gradient-midpoint-selected" } else { "" };
        midpoint_markers.push(rsx! {
            div {
                class: "jas-gradient-midpoint{sel_class}",
                "data-role": "midpoint",
                "data-midpoint-index": "{i}",
                style: "position:absolute;left:calc({mid_loc}% - 5px);top:2px;width:10px;height:10px;transform:rotate(45deg);background:#888;border:1px solid #333;box-sizing:border-box;pointer-events:none;",
            }
        });
    }
    let (app_band, dom_band) = (app.clone(), id.clone());
    let on_band_down = move |evt: Event<PointerData>| {
        let c = evt.data().client_coordinates();
        let (left, top, width) = slider_box(&dom_band);
        let Some(pair) = slider_midpoint_at(c.x - left, c.y - top, width, &midpoints) else { return };
        evt.stop_propagation();
        capture_pointer_on(&dom_band, evt.data().pointer_id());
        let (location, _) = slider_point(c.x, c.y, left, top, width);
        slider_send(&app_band, revision, "press_midpoint", serde_json::json!({"pair": pair, "location": location}));
    };

    let mut stop_markers: Vec<Element> = Vec::new();
    for (i, s) in stops_arr.iter().enumerate() {
        let loc = s.get("location").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let color = s.get("color").and_then(|v| v.as_str()).unwrap_or("#000000").to_string();
        let sel_class = if sel_stop == i as i64 { " jas-gradient-stop-selected" } else { "" };
        let (app_s, dom_s) = (app.clone(), id.clone());
        // Row 198: a double click on a stop selects it (`double_press`) and runs
        // the slider's declared double_click behaviors with event.value this
        // stop's colour (WIDGET_EVENTS.md §The stops kind), by the generic
        // handler every other widget's double_click uses.
        let mut stop_ctx = ctx.clone();
        if let Some(m) = stop_ctx.as_object_mut() {
            m.insert("event".into(), serde_json::json!({"value": color.clone()}));
        }
        let on_stop_dblclick = build_dblclick_handler(el, &stop_ctx, rctx);
        let app_d = app.clone();
        stop_markers.push(rsx! {
            div {
                class: "jas-gradient-stop{sel_class}",
                "data-role": "stop",
                "data-stop-index": "{i}",
                ondoubleclick: move |evt: Event<MouseData>| {
                    evt.stop_propagation();
                    let _ = app_d.borrow_mut().gradient_slider_gesture("double_press", &serde_json::json!({"index": i}));
                    if let Some(ref h) = on_stop_dblclick { h.call(evt); }
                },
                onpointerdown: move |evt: Event<PointerData>| {
                    evt.stop_propagation();
                    capture_pointer_on(&dom_s, evt.data().pointer_id());
                    let c = evt.data().client_coordinates();
                    let (left, top, width) = slider_box(&dom_s);
                    let (location, _) = slider_point(c.x, c.y, left, top, width);
                    slider_send(&app_s, revision, "press", serde_json::json!({"index": i, "location": location}));
                },
                style: "position:absolute;left:calc({loc}% - 7px);top:30px;width:14px;height:14px;border-radius:50%;background:{color};border:1.5px solid #333;box-sizing:border-box;cursor:grab;",
            }
        });
    }

    rsx! {
        div {
            id: "{id}",
            role: "group",
            "aria-label": ax_name.clone(),
            class: "jas-gradient-slider",
            "data-type": "gradient-slider",
            "data-bind-stops": "{stops_bind}",
            "data-bind-selected-stop-index": "{sel_stop_bind}",
            "data-bind-selected-midpoint-index": "{sel_mid_bind}",
            tabindex: "0",
            style: "position:relative;width:100%;height:44px;box-sizing:border-box;outline:none;",
            onclick: move |evt| { if let Some(ref h) = on_click { h.call(evt); } },
            onpointermove: on_move,
            onpointerup: on_up,
            onkeydown: on_key,
            div {
                class: "jas-gradient-slider-bar",
                "data-role": "bar",
                onpointerdown: on_bar_down,
                style: "position:absolute;left:0;right:0;top:14px;height:16px;background:{bar_bg};border-width:1px; border-style:solid; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);box-sizing:border-box;cursor:crosshair;",
            }
            div {
                class: "jas-gradient-midpoint-band",
                "data-role": "midpoint-band",
                onpointerdown: on_band_down,
                style: "position:absolute;left:0;right:0;top:0;height:14px;",
            }
            {midpoint_markers.into_iter()}
            {stop_markers.into_iter()}
        }
    }
}

fn render_color_bar(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the leaf's accessible name, on its root (a `div` needs a role,
    // or ARIA drops the name).
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    use crate::geometry::element::Color;

    let data_uri = crate::color_bar_picture::data_uri();
    let app = rctx.app.clone();
    let mut revision = rctx.revision;

    // An (x, y) pixel inside the 64 px bar, normalized and mapped by the ONE
    // colour-bar function every view and the engine share.
    let xy_to_color = |x: f64, y: f64, width: f64| -> Color {
        let (r, g, b) = crate::interpreter::color_util::color_bar_rgb(x / width.max(1.0), y / 64.0);
        Color::rgb(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0)
    };

    let read_width = || -> f64 {
        #[cfg(target_arch = "wasm32")]
        {
            web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.get_element_by_id("jas-yaml-color-bar"))
                .map(|el| el.client_width() as f64)
                .unwrap_or(200.0)
        }
        #[cfg(not(target_arch = "wasm32"))]
        { 200.0 }
    };

    let app_down = app.clone();
    let app_move = app.clone();
    let app_up = app.clone();
    let mut rev_down = revision;
    let mut rev_move = revision;
    let mut rev_up = revision;

    rsx! {
        div {
            id: "jas-yaml-color-bar",
            role: "img",
            "aria-label": ax_name.clone(),
            style: "width:100%;height:64px;cursor:crosshair;border-width:1px; border-style:solid; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);border-radius:1px;background-image:url('{data_uri}');background-size:100% 100%;background-repeat:no-repeat;user-select:none;-webkit-user-drag:none;",
            // Pointer-driven drag: down → set_active_color_live, move
            // (with button held) → live updates, up → final
            // set_active_color which pushes to recent. The element is
            // a div (not an img) so the browser doesn't intercept the
            // drag with native image-drag.
            onmousedown: move |evt: Event<MouseData>| {
                evt.stop_propagation();
                let coords = evt.data().element_coordinates();
                let color = xy_to_color(coords.x, coords.y, read_width());
                let app = app_down.clone();
                spawn(async move {
                    app.borrow_mut().set_active_color_live(color);
                    rev_down += 1;
                });
            },
            onmousemove: move |evt: Event<MouseData>| {
                if !evt.data().held_buttons().contains(dioxus::html::input_data::MouseButton::Primary) {
                    return;
                }
                let coords = evt.data().element_coordinates();
                let color = xy_to_color(coords.x, coords.y, read_width());
                let app = app_move.clone();
                spawn(async move {
                    app.borrow_mut().set_active_color_live(color);
                    rev_move += 1;
                });
            },
            onmouseup: move |evt: Event<MouseData>| {
                let coords = evt.data().element_coordinates();
                let color = xy_to_color(coords.x, coords.y, read_width());
                let app = app_up.clone();
                spawn(async move {
                    app.borrow_mut().set_active_color(color);
                    rev_up += 1;
                });
            },
        }
    }
}

/// Render a 2D color gradient for the color picker dialog.
/// Shows saturation (X) x brightness (Y) gradient colored by the current hue.
fn render_color_gradient(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the leaf's accessible name, on its root (a `div` needs a role,
    // or ARIA drops the name).
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    let style = build_style(el, ctx);

    // Get hue from bind expression
    let hue = el.get("bind")
        .and_then(|b| b.get("hue"))
        .and_then(|v| v.as_str())
        .map(|e| match expr::eval(e, ctx) { Value::Number(n) => n, _ => 0.0 })
        .unwrap_or(0.0);

    // Build CSS for the SB gradient at this hue
    let (r, g, b) = crate::interpreter::color_util::hsb_to_rgb(hue, 100.0, 100.0);
    let hue_css = format!("rgb({r},{g},{b})");

    // The gradient: white->hue on X, transparent->black on Y
    let bg = format!(
        "linear-gradient(to bottom, transparent, #000), linear-gradient(to right, #fff, {hue_css})"
    );

    let _ = rctx.app.clone();
    let mut dialog_signal = rctx.dialog_ctx.0;
    let mut rev_down = rctx.revision;
    let mut rev_move = rctx.revision;

    let xy_to_sb = move |x: f64, y: f64| -> (f64, f64) {
        let width = 180.0_f64;
        let height = 180.0_f64;
        crate::interpreter::color_util::gradient_sb(x / width, y / height)
    };

    let on_mousedown = move |evt: Event<MouseData>| {
        let coords = evt.data().element_coordinates();
        let (sat, bri) = xy_to_sb(coords.x, coords.y);
        if let Some(mut ds) = dialog_signal() {
            ds.set_value("s", serde_json::json!(sat.round() as i64));
            ds.set_value("b", serde_json::json!(bri.round() as i64));
            dialog_signal.set(Some(ds));
            rev_down += 1;
        }
    };

    let on_mousemove = move |evt: Event<MouseData>| {
        if !evt.data().held_buttons().contains(dioxus::html::input_data::MouseButton::Primary) {
            return;
        }
        let coords = evt.data().element_coordinates();
        let (sat, bri) = xy_to_sb(coords.x, coords.y);
        if let Some(mut ds) = dialog_signal() {
            ds.set_value("s", serde_json::json!(sat.round() as i64));
            ds.set_value("b", serde_json::json!(bri.round() as i64));
            dialog_signal.set(Some(ds));
            rev_move += 1;
        }
    };

    // Cursor position from current S and B
    let sat = el.get("bind")
        .and_then(|b| b.get("saturation"))
        .and_then(|v| v.as_str())
        .map(|e| match expr::eval(e, ctx) { Value::Number(n) => n, _ => 0.0 })
        .unwrap_or(0.0);
    let bri = el.get("bind")
        .and_then(|b| b.get("brightness"))
        .and_then(|v| v.as_str())
        .map(|e| match expr::eval(e, ctx) { Value::Number(n) => n, _ => 100.0 })
        .unwrap_or(100.0);
    let cursor_x = sat / 100.0 * 180.0;
    let cursor_y = (1.0 - bri / 100.0) * 180.0;

    rsx! {
        div {
            id: "{id}",
            role: "img",
            "aria-label": ax_name.clone(),
            style: "width:180px;height:180px;background:{bg};border-width:1px; border-style:solid; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);cursor:crosshair;position:relative;user-select:none;-webkit-user-drag:none;{style}",
            onmousedown: on_mousedown,
            onmousemove: on_mousemove,
            // Position indicator circle
            div {
                style: "position:absolute;left:{cursor_x - 5.0}px;top:{cursor_y - 5.0}px;width:10px;height:10px;border:2px solid #fff;border-radius:50%;pointer-events:none;box-sizing:border-box;box-shadow:0 0 2px rgba(0,0,0,0.5);",
            }
        }
    }
}

/// Render a vertical hue bar for the color picker dialog.
///
/// The bar's gradient and value channel are driven by
/// `dialog.radio_channel` (h / s / b / r / g / bl). For H the bar is a
/// hue rainbow; for the other channels it ramps that one channel from
/// 0 to its max while holding the others at their current values.
/// The hue strip's H-mode picture, top to bottom: red, magenta, blue, cyan,
/// green, yellow, red. TOP IS MAX, as the strip's pick reads every channel
/// ([`hue_bar_value`]). Until 2026-10-30 it was drawn the other way up
/// (red, yellow, ...), so a click on the drawn yellow picked magenta; only
/// the two ends agreed, both being red.
const HUE_BAR_H_GRADIENT: &str = "linear-gradient(to bottom, #f00, #f0f, #00f, #0ff, #0f0, #ff0, #f00)";

/// A pointer `y` on the strip as its channel's value: top (`y = 0`) is `max`,
/// the bottom is 0, for every channel.
fn hue_bar_value(y: f64, height: f64, max: f64) -> f64 {
    crate::interpreter::color_util::strip_value(y / height, max)
}

fn render_color_hue_bar(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the leaf's accessible name, on its root (a `div` needs a role,
    // or ARIA drops the name).
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    let style = build_style(el, ctx);

    // Active radio channel determines the bar's appearance + value.
    let channel = match expr::eval("dialog.radio_channel", ctx) {
        Value::Str(s) => s,
        _ => "h".to_string(),
    };

    // Read current color components for the gradient (non-target
    // channels stay fixed; target channel is what the bar selects).
    let get_num = |expr_str: &str, default: f64| -> f64 {
        match expr::eval(expr_str, ctx) {
            Value::Number(n) => n,
            _ => default,
        }
    };
    let h = get_num("dialog.h", 0.0);
    let s = get_num("dialog.s", 100.0);
    let b = get_num("dialog.b", 100.0);
    let r = get_num("dialog.r", 255.0) as u8;
    let g = get_num("dialog.g", 0.0) as u8;
    let bl = get_num("dialog.bl", 0.0) as u8;

    use crate::interpreter::color_util::hsb_to_rgb;

    // Helper: format a HSB triple as `rgb(R,G,B)`.
    let hsb_css = |h: f64, s: f64, b: f64| -> String {
        let (rr, gg, bb) = hsb_to_rgb(h, s, b);
        format!("rgb({rr},{gg},{bb})")
    };

    // Build the gradient + value range for the active channel.
    let (bg, current_value, max_value) = match channel.as_str() {
        "s" => {
            // Saturation ramp at current h+b — top (high sat) to bottom (low).
            let top = hsb_css(h, 100.0, b);
            let bot = hsb_css(h, 0.0, b);
            (format!("linear-gradient(to bottom, {top}, {bot})"), s, 100.0)
        }
        "b" => {
            // Brightness ramp at current h+s — top (high) to bottom (black).
            let top = hsb_css(h, s, 100.0);
            let bot = hsb_css(h, s, 0.0);
            (format!("linear-gradient(to bottom, {top}, {bot})"), b, 100.0)
        }
        "r" => {
            // Red ramp at current g+bl — top (255 red) to bottom (0 red).
            (format!("linear-gradient(to bottom, rgb(255,{g},{bl}), rgb(0,{g},{bl}))"), r as f64, 255.0)
        }
        "g" => {
            (format!("linear-gradient(to bottom, rgb({r},255,{bl}), rgb({r},0,{bl}))"), g as f64, 255.0)
        }
        "bl" => {
            (format!("linear-gradient(to bottom, rgb({r},{g},255), rgb({r},{g},0))"), bl as f64, 255.0)
        }
        // Default H: the rainbow, TOP = MAX like every channel above, so the
        // pick (`hue_bar_value`) lands on the hue drawn under it.
        _ => (HUE_BAR_H_GRADIENT.to_string(), h, 359.0),
    };

    let mut dialog_signal = rctx.dialog_ctx.0;
    let mut rev_down = rctx.revision;
    let mut rev_move = rctx.revision;
    let channel_for_handler = channel.clone();

    // For top-is-max channels (every channel here), y=0 is max and
    // y=height is 0. Convert pointer y → channel value.
    let max_val_for_handler = max_value;
    let channel_for_down = channel_for_handler.clone();
    let channel_for_move = channel_for_handler.clone();
    let y_to_val = move |y: f64, max: f64| -> f64 { hue_bar_value(y, 180.0, max) };

    let on_mousedown = move |evt: Event<MouseData>| {
        let new_val = y_to_val(evt.data().element_coordinates().y, max_val_for_handler);
        if let Some(mut ds) = dialog_signal() {
            ds.set_value(&channel_for_down, serde_json::json!(new_val.round() as i64));
            dialog_signal.set(Some(ds));
            rev_down += 1;
        }
    };

    let on_mousemove = move |evt: Event<MouseData>| {
        if !evt.data().held_buttons().contains(dioxus::html::input_data::MouseButton::Primary) {
            return;
        }
        let new_val = y_to_val(evt.data().element_coordinates().y, max_val_for_handler);
        if let Some(mut ds) = dialog_signal() {
            ds.set_value(&channel_for_move, serde_json::json!(new_val.round() as i64));
            dialog_signal.set(Some(ds));
            rev_move += 1;
        }
    };

    // Indicator y from current channel value (top = max).
    let indicator_y = (max_value - current_value) / max_value * 180.0;

    rsx! {
        div {
            id: "{id}",
            role: "img",
            "aria-label": ax_name.clone(),
            style: "width:32px;height:180px;background:{bg};border-width:1px; border-style:solid; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);cursor:crosshair;position:relative;user-select:none;-webkit-user-drag:none;{style}",
            onmousedown: on_mousedown,
            onmousemove: on_mousemove,
            // Position indicator arrow
            div {
                style: "position:absolute;left:-2px;right:-2px;top:{indicator_y - 1.0}px;height:3px;background:#fff;border:1px solid #000;pointer-events:none;box-sizing:border-box;",
            }
        }
    }
}

/// Row 332: `aria-hidden` for a leaf of a decoration kind
/// ([`DECORATION_KINDS`](crate::interpreter::foreach::DECORATION_KINDS), the
/// fixture's `decoration` column), and `None` (no attribute) for any other
/// kind. A decoration kind is drawn for the eye only: the control beside it
/// carries the name, so a screen reader that stopped on it would hear nothing.
/// Chrome already ignores the empty divs a separator and a spacer draw
/// (measured 11-29: 4 of 4 Character separators `ignored`), so on those two
/// the attribute changes no reading today; it keeps them hidden if either
/// renderer ever draws content.
fn decoration_hidden(kind: &str) -> Option<&'static str> {
    crate::interpreter::foreach::DECORATION_KINDS.contains(&kind).then_some("true")
}

/// Row 335: `data-decoration="<kind>"` for a leaf of a decoration kind, and
/// `None` for any other. It names the population GUIEYES
/// `decoration_kinds_hidden` reads (most decoration nodes carry no id), and it
/// is set at the same site as [`decoration_hidden`], so the live arm reads the
/// attribute on exactly the nodes that were meant to carry it.
fn decoration_mark(kind: &str) -> Option<&'static str> {
    crate::interpreter::foreach::DECORATION_KINDS.iter().copied().find(|k| *k == kind)
}

fn render_separator(el: &serde_json::Value, _ctx: &serde_json::Value) -> Element {
    let orientation = el.get("orientation").and_then(|o| o.as_str()).unwrap_or("horizontal");
    let style = if orientation == "vertical" {
        "width:1px;background-color:var(--jas-border,#555);align-self:stretch;"
    } else {
        "height:1px;background-color:var(--jas-border,#555);width:100%;"
    };
    rsx! { div { "aria-hidden": decoration_hidden("separator"), "data-decoration": decoration_mark("separator"), style: "{style}" } }
}

fn render_spacer(el: &serde_json::Value, ctx: &Scope) -> Element {
    let style = spacer_style(el, ctx);
    rsx! { div { "aria-hidden": decoration_hidden("spacer"), "data-decoration": decoration_mark("spacer"), style: "{style}" } }
}

/// The CSS for a `spacer` (row 189). A spacer that declares `style.width` is
/// exactly that wide and does not grow or shrink; only a spacer with no width
/// is flexible. The width may be a number or a `{{...}}` template (the Layers
/// indent); one that does not resolve to a number is 0, since the author
/// declared a width. The planner's law (`panel_layout`) and JasSwift's
/// `YamlElementView.spacerWidth`.
fn spacer_style(el: &serde_json::Value, ctx: &serde_json::Value) -> String {
    let Some(raw) = el.get("style").and_then(|s| s.get("width")).filter(|w| !w.is_null()) else {
        return "flex:1;".to_string();
    };
    let w = match raw {
        serde_json::Value::Number(n) => n.as_f64().unwrap_or(0.0),
        serde_json::Value::String(t) => {
            let resolved = expr::eval_text(t, ctx);
            let r = resolved.trim();
            r.strip_suffix("px").unwrap_or(r).trim().parse::<f64>().unwrap_or(0.0)
        }
        _ => 0.0,
    }
    .max(0.0);
    format!("width:{w}px;flex:0 0 {w}px;")
}

fn render_disclosure(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    let label = el.get("label").and_then(|l| l.as_str()).unwrap_or("");
    let label_text = if label.contains("{{") {
        expr::eval_text(label, ctx)
    } else {
        label.to_string()
    };
    let id = get_id(el);
    let children = render_children(el, ctx, rctx);

    rsx! {
        details {
            id: "{id}",
            open: true,
            summary {
                style: "cursor:pointer;font-weight:bold;font-size:11px;padding:2px 4px;color:var(--jas-text,#ccc);",
                "{label_text}"
            }
            for child in children {
                {child}
            }
        }
    }
}

fn render_fill_stroke_widget(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    use crate::document::controller::{
        FillSummary, StrokeSummary,
        selection_stroke_summary,
    };
    use crate::geometry::element::Stroke;
    use crate::geometry::element::Color;

    let app = rctx.app.clone();

    let (fill_summary, stroke_summary, default_fill, default_stroke, fill_on_top) = {
        let st = app.borrow();
        let fill_on_top = st.fill_on_top;
        if let Some(tab) = st.tab() {
            let doc = tab.model.document();
            (
                st.active_fill_summary(),
                selection_stroke_summary(doc),
                tab.model.default_fill,
                tab.model.default_stroke,
                fill_on_top,
            )
        } else {
            (
                FillSummary::NoSelection,
                StrokeSummary::NoSelection,
                None,
                Some(Stroke::new(Color::BLACK, 1.0)),
                fill_on_top,
            )
        }
    };

    let wrapper_style = build_style(el, ctx);
    rsx! {
        div {
            style: "{wrapper_style}",
            crate::workspace::fill_stroke_widget::FillStrokeWidgetView {
                fill_summary,
                stroke_summary,
                default_fill,
                default_stroke,
                fill_on_top,
            }
        }
    }
}

fn render_panel(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    if let Some(content) = el.get("content") {
        // Route widget events inside this panel to the correct per-panel
        // state struct on AppState. The mapping keys match the content
        // ids produced by interpreter::workspace::panel_kind_to_content_id.
        let panel_kind = el.get("id").and_then(|v| v.as_str()).and_then(|id| match id {
            "layers_panel_content"     => Some(PanelKind::Layers),
            "color_panel_content"      => Some(PanelKind::Color),
            "swatches_panel_content"   => Some(PanelKind::Swatches),
            "brushes_panel_content"    => Some(PanelKind::Brushes),
            "stroke_panel_content"     => Some(PanelKind::Stroke),
            "properties_panel_content" => Some(PanelKind::Properties),
            "character_panel_content"  => Some(PanelKind::Character),
            "paragraph_panel_content"  => Some(PanelKind::Paragraph),
            "artboards_panel_content"  => Some(PanelKind::Artboards),
            "opacity_panel_content"    => Some(PanelKind::Opacity),
            "align_panel_content"      => Some(PanelKind::Align),
            "boolean_panel_content"    => Some(PanelKind::Boolean),
            "magic_wand_panel_content" => Some(PanelKind::MagicWand),
            "symbols_panel_content"    => Some(PanelKind::Symbols),
            "gradient_panel_content"   => Some(PanelKind::Gradient),
            "concepts_panel_content"   => Some(PanelKind::Concepts),
            _ => None,
        });
        let mut child = rctx.clone();
        child.panel_kind = panel_kind;
        // Path B preview: render this panel from the shared canonical layout
        // pass (absolute rects) instead of framework flex. Opt-in via the
        // JAS_PATH_B=1 env var and restricted to the panels the cross-app
        // byte-gate covers (everything except color / gradient / layers, whose
        // composite widgets the v1 pass cannot size yet), so it is zero-risk to
        // shipped panels. This is the Phase-1 "render each app from the pass
        // behind a flag" mechanism from PATH_B_DESIGN.md; broadens with the corpus.
        let pid = el.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let path_b_unsupported = matches!(
            pid,
            "color_panel_content" | "gradient_panel_content" | "layers_panel_content"
                | "swatches_panel_content" | "brushes_panel_content"
        );
        if path_b_enabled() && !pid.is_empty() && !path_b_unsupported {
            return render_panel_absolute(el, content, ctx, &child);
        }
        render_el(content, ctx, &child)
    } else {
        render_placeholder(el, ctx, rctx)
    }
}

/// Whether to render panels from the shared Path B layout pass (preview).
///
/// The app runs as wasm in the browser, where there is no process env, so the
/// toggle is the `?path_b=1` URL query param (no rebuild needed to flip it). A
/// native build (if ever) falls back to the `JAS_PATH_B=1` env var used by the
/// other apps.
fn path_b_enabled() -> bool {
    // Default-ON after the five-app sign-off; opt OUT with `?path_b=0`
    // (wasm) or JAS_PATH_B=0 (native).
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.location().search().ok())
            .map(|s| !s.contains("path_b=0"))
            .unwrap_or(true)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::env::var("JAS_PATH_B").map(|v| v != "0").unwrap_or(true)
    }
}

/// The canonical Path B content width in a dock: the dock's 240 less its 12.
pub(crate) const PATH_B_DOCK_W: i64 = 228;

/// The Path B width beside a dock scrollbar `scrollbar_px` wide (row 66 (b)).
/// A classic scrollbar takes layout width from the dock's client box; an
/// overlay one takes none.
pub(crate) fn path_b_avail_w(scrollbar_px: i64) -> i64 {
    PATH_B_DOCK_W - scrollbar_px.clamp(0, PATH_B_DOCK_W)
}

/// The width a dock column's reserved scrollbar gutter takes, measured once:
/// 0 where scrollbars overlay the content (macOS by default), about 16 px on
/// Windows and Linux Chrome. Off the web there is no scrollbar.
pub(crate) fn scrollbar_px() -> i64 {
    #[cfg(target_arch = "wasm32")]
    {
        thread_local! {
            static SCROLLBAR_PX: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) };
        }
        if let Some(px) = SCROLLBAR_PX.with(|c| c.get()) {
            return px;
        }
        // A 100-px box off screen that reserves its gutter exactly as the dock
        // does (`scrollbar-gutter:stable`): offsetWidth - clientWidth is the
        // width the dock gives up, which is what Path B must leave. Measuring a
        // SCROLLING box instead read its bar, and the two differ under Chromium's
        // --hide-scrollbars (Linux CI: a 0-px bar beside a 15-px gutter, so the
        // body stayed 228 in a 223 client). Unmeasurable reads as 0, the
        // canonical 228.
        let px = (|| {
            use wasm_bindgen::JsCast;
            let doc = web_sys::window()?.document()?;
            let body = doc.body()?;
            let probe: web_sys::HtmlElement = doc.create_element("div").ok()?.dyn_into().ok()?;
            // The whole style as the ATTRIBUTE: `style().set_property("cssText", ..)`
            // sets nothing (cssText is not a property name), the box then has no
            // overflow, and every browser read 0 (measured on #1023's bundle).
            probe.set_attribute("style",
                "position:absolute;top:-1000px;left:-1000px;width:100px;height:100px;overflow-y:auto;scrollbar-gutter:stable;visibility:hidden;").ok()?;
            let node: &web_sys::Node = probe.as_ref();
            body.append_child(node).ok()?;
            let w = (probe.offset_width() - probe.client_width()) as i64;
            let _ = body.remove_child(node);
            Some(w.max(0))
        })().unwrap_or(0);
        SCROLLBAR_PX.with(|c| c.set(Some(px)));
        px
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        0
    }
}

/// Render a panel from the canonical Path B layout pass: each leaf widget is
/// placed in an absolutely-positioned box at its computed rect, inside a
/// position:relative panel of the computed height. Containers contribute
/// layout only (no box). Width is the canonical content width (dock 240 - 12).
///
/// Row 290: a leaf inside an identified foreach iteration is drawn inside a
/// `div` whose id is `<foreach id>#<k>` (nested, outermost first), as Swift's
/// Path B draws its accessibility layers (row 281), so a level-2 driver can
/// scope a step's `at` to iteration k (`[id="ap_list#1"]`). The layer div is
/// unstyled, so it is not positioned: its leaves stay placed against the
/// panel at their plan rects, and the leaves keep their plan (paint) order
/// ([`iteration_layers`](crate::interpreter::panel_layout::iteration_layers)).
fn render_panel_absolute(
    panel_el: &serde_json::Value,
    _content: &serde_json::Value,
    ctx: &Scope,
    rctx: &RenderCtx,
) -> Element {
    let avail_w = path_b_avail_w(scrollbar_px());
    // Path B preview: render from the shared pass with the live eval scope `ctx`
    // so foreach lists + text bindings resolve to real data. avail_h=0 keeps the
    // panel content-height in the preview. `render_plan` carries each leaf's node
    // AND its (child) scope, so foreach-expanded rows render with their per-row
    // scope — a flat `node_at_path` over `children` cannot resolve a foreach row,
    // whose node comes from the `do` template, not from `children[i]`.
    let plan = crate::interpreter::panel_layout::render_plan(panel_el, avail_w, 0, ctx);
    let panel_h = plan.height;

    // Draw chrome FIRST so it sits BEHIND the leaves (z-order). Each chrome entry
    // is a layout-only container carrying a border/background (e.g. a selected-row
    // highlight). Render it with its children stripped — drop the `children` / `do`
    // / `foreach` keys so only the container's own border/background is produced
    // (not its content) — reusing the existing single-node renderer (its own
    // border/background/bind resolution) at the entry's rect.
    let mut chrome: Vec<Element> = Vec::new();
    for entry in &plan.chrome {
        let (x, y, w, h) = (entry.x, entry.y, entry.w, entry.h);
        let stripped = match entry.node.as_object() {
            Some(obj) => {
                let mut m = obj.clone();
                m.remove("children");
                m.remove("do");
                m.remove("foreach");
                serde_json::Value::Object(m)
            }
            None => entry.node.clone(),
        };
        let inner = render_el(&stripped, &entry.ctx, rctx);
        let st = format!(
            "position:absolute;left:{x}px;top:{y}px;width:{w}px;height:{h}px;overflow:hidden;"
        );
        chrome.push(rsx! { div { style: "{st}", {inner} } });
    }

    let mut placed: Vec<Option<Element>> = Vec::new();
    for leaf in &plan.leaves {
        let (x, y, w, h) = (leaf.x, leaf.y, leaf.w, leaf.h);
        // Render the leaf node with ITS scope (the child/per-row ctx).
        let inner = render_el(&leaf.node, &leaf.ctx, rctx);
        let st = format!(
            "position:absolute;left:{x}px;top:{y}px;width:{w}px;height:{h}px;overflow:hidden;"
        );
        placed.push(Some(rsx! { div { style: "{st}", {inner} } }));
    }
    let chains: Vec<Vec<String>> = plan.leaves.iter()
        .map(|l| crate::interpreter::panel_layout::iteration_chain(&l.path, &plan.repeats))
        .collect();
    let leaves = iteration_layer_elements(
        crate::interpreter::panel_layout::iteration_layers(&chains), &mut placed);

    let outer = format!("position:relative;width:{avail_w}px;height:{panel_h}px;color:var(--jas-text,#ccc);");
    rsx! {
        div {
            style: "{outer}",
            for entry in chrome {
                {entry}
            }
            for leaf in leaves {
                {leaf}
            }
        }
    }
}

/// Row 290: the placed Path B leaves (each taken once, by its plan index)
/// inside their iteration layers, an unstyled `div id="<foreach id>#<k>"`
/// per layer (see [`render_panel_absolute`]).
fn iteration_layer_elements(
    layers: Vec<crate::interpreter::panel_layout::IterationLayer>,
    placed: &mut Vec<Option<Element>>,
) -> Vec<Element> {
    use crate::interpreter::panel_layout::IterationLayer;
    layers.into_iter().filter_map(|layer| match layer {
        IterationLayer::Leaf(i) => placed.get_mut(i).and_then(Option::take),
        IterationLayer::Iteration(id, kids) => {
            let inner = iteration_layer_elements(kids, placed);
            Some(rsx! { div { id: "{id}", for e in inner { {e} } } })
        }
    }).collect()
}

/// A flattened row from the document tree, ready for rendering.
#[derive(Clone)]
struct TreeRow {
    path: Vec<usize>,
    depth: usize,
    eye_icon_svg: String,
    lock_icon_svg: String,
    twirl_svg: String,     // empty for leaf elements
    preview_svg: String,   // fitted-viewBox SVG fragment for the thumbnail
    is_container: bool,
    display_name: String,
    is_named: bool,
    /// True when this row survives only because a DESCENDANT needs it.
    ///
    /// A tree cannot draw a child without its parent row, so both the type
    /// filter and the search carry ancestors of surviving rows. Those rows are
    /// scaffolding, not content: JYH ruled 2026-07-30 that they are CARRIED,
    /// NEVER MATCHED, and render dimmed.
    ///
    /// `layers.yaml` has declared this convention since April -- "ancestor
    /// nodes of matching elements are shown to preserve tree context but are
    /// DIMMED" -- with a `node.search_ancestor_only` variable in SCHEMA.md and
    /// an `opacity` bind in `lp_tree`'s row template (`do`). No port implemented
    /// it, and none could: no native tree reads the template, since both draw tree rows
    /// natively. The bind has never executed anywhere.
    ancestor_only: bool,

    /// The token the type filter matches, derived from the ELEMENT.
    ///
    /// Kept as its own field rather than recovered from `display_name`,
    /// because a display name is a PRESENTATION of the element and the type
    /// is a FACT about it — see `tree_type_value`.
    type_value: &'static str,
    is_selected: bool,
    is_renaming: bool,
    is_collapsed: bool,
    is_panel_selected: bool,
    layer_color: String,
    visibility_str: String, // "preview", "outline", "invisible"
}

// ─── Tree view helpers ────────────────────────────────────────
//
// Hoisted from render_tree_view so the main function focuses on
// interaction / rsx! assembly rather than data-flattening plumbing.
// Pure utilities: no AppState, no closures — only element geometry,
// paths, and icon lookup.

use crate::geometry::element::{Element as GeoElement, Visibility};
use std::collections::HashSet as TreeHashSet;

const LAYER_COLORS: [&str; 9] = [
    "#4a90d9", "#d94a4a", "#4ad94a", "#4a4ad9", "#d9d94a",
    "#d94ad9", "#4ad9d9", "#b0b0b0", "#2a7a2a",
];

/// The colour a native tree row draws for `elem` (STATUS-jas row 146): a
/// layer's STORED colour (#962) wins; a top-level layer with none takes the
/// nine-colour index cycle (`index_at_top`), a nested one with none inherits;
/// anything else inherits. Only the fallback is synthesised, so a stored
/// colour is never drawn as a different one. Mirrors Swift's `rowLayerColor`.
fn native_layer_color(elem: &GeoElement, index_at_top: Option<usize>, inherited: &str) -> String {
    match elem {
        GeoElement::Layer(le) => match (&le.color, index_at_top) {
            (Some(c), _) => c.clone(),
            (None, Some(i)) => LAYER_COLORS[i % LAYER_COLORS.len()].to_string(),
            (None, None) => inherited.to_string(),
        },
        _ => inherited.to_string(),
    }
}

fn tree_icon_svg(icon_name: &str) -> String {
    let ws = super::workspace::Workspace::load();
    if let Some(ws) = &ws {
        if let Some(icon_def) = ws.icons().get(icon_name) {
            let viewbox = icon_def.get("viewbox").and_then(|v| v.as_str()).unwrap_or("0 0 16 16");
            let svg_inner = icon_def.get("svg").and_then(|v| v.as_str()).unwrap_or("");
            return format!(
                r#"<svg viewBox="{viewbox}" width="14" height="14" xmlns="http://www.w3.org/2000/svg">{svg_inner}</svg>"#
            );
        }
    }
    String::new()
}

fn tree_type_label(elem: &GeoElement) -> &'static str {
    crate::interpreter::document_views::tree_type_label(elem)
}

// The Layers type filter lives in `algorithms::layers_filter` -- a PURE
// function of paths and type tokens, moved out of this web-gated module so the
// shared corpus reader can drive it in a native build (and so port six's native
// frontend can use it without linking the web renderer).
// `check_native_core_tests.py` is what insisted, and it was right.
use crate::algorithms::layers_filter::{type_filter_keep as tree_type_filter_keep,
                                      type_value as tree_type_value};

/// The Layers row thumbnail: one copy, in [`crate::element_preview`], which
/// the FFI build also compiles (this module is web-only), so the plan a native
/// shell draws carries the same SVG this tree draws.
fn tree_preview_svg(elem: &GeoElement) -> String {
    crate::element_preview::preview_svg(elem)
}

/// The first node under `node` (depth first) whose `id` is `want`, as written
/// in the spec (a template id matches by its template form).
fn node_with_id<'a>(node: &'a serde_json::Value, want: &str) -> Option<&'a serde_json::Value> {
    match node {
        serde_json::Value::Object(map) => {
            if map.get("id").and_then(|v| v.as_str()) == Some(want) {
                return Some(node);
            }
            map.values().find_map(|v| node_with_id(v, want))
        }
        serde_json::Value::Array(items) => items.iter().find_map(|v| node_with_id(v, want)),
        _ => None,
    }
}

/// Row 316 (309d) step 3: the accessibility attributes `[row, select square]`
/// of one row of the native Layers tree. The tree draws its rows from the
/// document, not from the spec's `do`, so the words are taken from the SPEC's
/// templates (the tree_view's `do.summary` for the row, its `lp_select`
/// node's summary for the square) and resolved against the engine's own row
/// (`document_views::element_tree`) bound as the row's `node`, by the rule
/// every container follows ([`container_ax`]). The words live in layers.yaml;
/// a row the engine has no entry for is unlabelled.
fn tree_row_ax(tree_el: &serde_json::Value, row: Option<&serde_json::Value>)
    -> [(Option<&'static str>, Option<String>); 2]
{
    let Some(row) = row else { return Default::default() };
    let scope = serde_json::json!({"node": row, crate::interpreter::foreach::ROW_AS: "node"});
    let null = serde_json::Value::Null;
    let do_node = tree_el.get("do").unwrap_or(&null);
    let select = node_with_id(do_node, "lp_select").unwrap_or(&null);
    [container_ax(do_node, &scope), container_ax(select, &scope)]
}

/// Row 338: whether the native Layers tree hides each row's thumbnail, as
/// the SPEC says: the thumbnail realises the tree's `lp_preview` node, so it
/// is hidden exactly when that node's kind is a decoration kind
/// ([`decoration_hidden`]). Read from the spec, as [`tree_row_ax`] reads the
/// row's words; a tree with no `lp_preview` hides nothing.
fn tree_preview_hidden(tree_el: &serde_json::Value) -> Option<&'static str> {
    let kind = node_with_id(tree_el.get("do")?, "lp_preview")?.get("type")?.as_str()?;
    decoration_hidden(kind)
}

/// Row 343: the accessible names `[eye, lock, twirl]` of one row of the native
/// Layers tree, from the SPEC's nodes (`lp_eye`, `lp_lock`, `lp_twirl`, each an
/// `icon_button`) by the leaf rule ([`crate::interpreter::foreach::leaf_ax_label`]),
/// resolved against the engine's own row bound as `node`, as [`tree_row_ax`]
/// names the row and its square. A missing node, or a row the engine has no
/// entry for, names nothing.
fn tree_row_buttons_ax(tree_el: &serde_json::Value, row: Option<&serde_json::Value>) -> [Option<String>; 3] {
    let Some(row) = row else { return Default::default() };
    let scope = serde_json::json!({"node": row, crate::interpreter::foreach::ROW_AS: "node"});
    let Some(do_node) = tree_el.get("do") else { return Default::default() };
    ["lp_eye", "lp_lock", "lp_twirl"].map(|id| {
        node_with_id(do_node, id).and_then(|n| crate::interpreter::foreach::leaf_ax_label(n, &scope))
    })
}

fn tree_elem_display_name(elem: &GeoElement) -> (String, bool) {
    // Every element's name lives in common.name. The bracket-type
    // fallback shows when the name is unset.
    if let Some(n) = elem.common().name.as_deref() {
        if !n.is_empty() {
            return (n.to_string(), true);
        }
    }
    (format!("<{}>", tree_type_label(elem)), false)
}

fn tree_flatten_rc_children(
    children: &[std::rc::Rc<GeoElement>],
    depth: usize,
    path_prefix: &[usize],
    layer_color: &str,
    selected_paths: &TreeHashSet<Vec<usize>>,
    collapsed_paths: &TreeHashSet<Vec<usize>>,
    panel_selection: &[Vec<usize>],
    renaming_path: &Option<Vec<usize>>,
    inherited_visibility: Visibility,
    rows: &mut Vec<TreeRow>,
) {
    for (i, child_rc) in children.iter().enumerate().rev() {
        let child = child_rc.as_ref();
        let mut path = path_prefix.to_vec();
        path.push(i);

        let is_container = child.is_group_or_layer();
        // AT OR UNDER a selected path, not an exact match: selecting a group
        // marks its members' rows too (RULED 2026-07-29). The shorthand is
        // expanded HERE rather than by writing descendants into
        // `doc.selection` -- see `path_is_selected_or_under`.
        let is_selected = crate::document::controller::path_is_selected_or_under(
            selected_paths, &path);
        let is_renaming = renaming_path.as_ref() == Some(&path);
        let is_collapsed = collapsed_paths.contains(&path);
        let is_panel_selected = panel_selection.contains(&path);

        let current_layer_color = native_layer_color(child, (path.len() == 1).then_some(i), layer_color);

        // Effective visibility = most restrictive of ancestor + self,
        // matching Document::effective_visibility (Preview > Outline >
        // Invisible). The eye icon and visibility_str reflect what the
        // user actually sees on canvas, so a child of an invisible
        // group renders an invisible eye even if the child's own
        // setting is Preview.
        let effective_vis = std::cmp::min(inherited_visibility, child.visibility());
        let vis_str = match effective_vis {
            Visibility::Preview => "preview",
            Visibility::Outline => "outline",
            Visibility::Invisible => "invisible",
        };
        let eye_icon = match effective_vis {
            Visibility::Preview => "eye_preview",
            Visibility::Outline => "eye_outline",
            Visibility::Invisible => "eye_invisible",
        };
        let lock_icon = if child.locked() { "lock_locked" } else { "lock_unlocked" };

        let twirl_svg = if is_container {
            tree_icon_svg(if is_collapsed { "twirl_closed" } else { "twirl_open" })
        } else {
            String::new()
        };
        let (display_name, is_named) = tree_elem_display_name(child);

        let preview_svg = tree_preview_svg(child);
        rows.push(TreeRow {
            path: path.clone(),
            depth,
            eye_icon_svg: tree_icon_svg(eye_icon),
            lock_icon_svg: tree_icon_svg(lock_icon),
            twirl_svg,
            preview_svg,
            is_container,
            display_name,
            is_named,
            is_selected,
            is_renaming,
            is_collapsed,
            is_panel_selected,
            ancestor_only: false,
            type_value: tree_type_value(child),
            layer_color: current_layer_color.clone(),
            visibility_str: vis_str.to_string(),
        });

        if !is_collapsed {
            if let Some(grandchildren) = child.children() {
                tree_flatten_rc_children(
                    grandchildren, depth + 1, &path, &current_layer_color,
                    selected_paths, collapsed_paths, panel_selection, renaming_path,
                    effective_vis, rows,
                );
            }
        }
    }
}

fn tree_flatten_layers(
    layers: &[GeoElement],
    selected_paths: &TreeHashSet<Vec<usize>>,
    collapsed_paths: &TreeHashSet<Vec<usize>>,
    panel_selection: &[Vec<usize>],
    renaming_path: &Option<Vec<usize>>,
) -> Vec<TreeRow> {
    let mut rows = Vec::new();
    for (i, elem) in layers.iter().enumerate().rev() {
        let path = vec![i];
        let is_container = elem.is_group_or_layer();
        // AT OR UNDER a selected path, not an exact match: selecting a group
        // marks its members' rows too (RULED 2026-07-29). The shorthand is
        // expanded HERE rather than by writing descendants into
        // `doc.selection` -- see `path_is_selected_or_under`.
        let is_selected = crate::document::controller::path_is_selected_or_under(
            selected_paths, &path);
        let is_renaming = renaming_path.as_ref() == Some(&path);
        let is_collapsed = collapsed_paths.contains(&path);
        let is_panel_selected = panel_selection.contains(&path);
        let layer_color = native_layer_color(elem, Some(i), "");

        let vis_str = match elem.visibility() {
            Visibility::Preview => "preview",
            Visibility::Outline => "outline",
            Visibility::Invisible => "invisible",
        };
        let eye_icon = match elem.visibility() {
            Visibility::Preview => "eye_preview",
            Visibility::Outline => "eye_outline",
            Visibility::Invisible => "eye_invisible",
        };
        let lock_icon = if elem.locked() { "lock_locked" } else { "lock_unlocked" };
        let twirl_svg = if is_container {
            tree_icon_svg(if is_collapsed { "twirl_closed" } else { "twirl_open" })
        } else {
            String::new()
        };
        let (display_name, is_named) = tree_elem_display_name(elem);

        let preview_svg = tree_preview_svg(elem);
        rows.push(TreeRow {
            path: path.clone(),
            depth: 0,
            eye_icon_svg: tree_icon_svg(eye_icon),
            lock_icon_svg: tree_icon_svg(lock_icon),
            twirl_svg,
            preview_svg,
            is_container,
            display_name,
            is_named,
            is_selected,
            is_renaming,
            is_collapsed,
            is_panel_selected,
            ancestor_only: false,
            type_value: tree_type_value(elem),
            layer_color: layer_color.clone(),
            visibility_str: vis_str.to_string(),
        });

        if !is_collapsed {
            if let Some(children) = elem.children() {
                // Inherit the layer's visibility into the child walk so
                // descendants render the cascaded eye state (an
                // invisible layer makes every child row's eye render
                // invisible too).
                tree_flatten_rc_children(
                    children, 1, &path, &layer_color,
                    selected_paths, collapsed_paths, panel_selection, renaming_path,
                    elem.visibility(), &mut rows,
                );
            }
        }
    }
    rows
}

// ──────────────────────────────────────────────────────────────

/// Schedule a focus + select on the inline rename input for `path`,
/// after Dioxus has rendered the input element. The input has
/// `autofocus: true` but the browser blocks autofocus when another
/// element already has focus (the layers panel container, in
/// practice) — so we have to call .focus() explicitly. Uses
/// requestAnimationFrame so the call lands after the next paint when
/// the input element exists in the DOM.
#[cfg(target_arch = "wasm32")]
fn schedule_focus_rename_input(path: &[usize]) {
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;
    let id = format!(
        "lp_rename_{}",
        path.iter().map(|i| i.to_string()).collect::<Vec<_>>().join("_"),
    );
    let cb = Closure::once(Box::new(move || {
        if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
            if let Some(el) = doc.get_element_by_id(&id) {
                if let Ok(input) = el.dyn_into::<web_sys::HtmlInputElement>() {
                    let _ = input.focus();
                    input.select();
                }
            }
        }
    }) as Box<dyn FnOnce()>);
    if let Some(win) = web_sys::window() {
        let _ = win.request_animation_frame(cb.as_ref().unchecked_ref());
    }
    cb.forget();
}

#[cfg(not(target_arch = "wasm32"))]
fn schedule_focus_rename_input(_path: &[usize]) {}

/// Row 111 (STATUS-flask 886; `actions.yaml` toggle_panel): the dock GROUP that
/// a Window > <panel> act should bring into view, when the act left the panel
/// ON SCREEN; `None` when it hid it. Its DOM id is `test_hook::dock_group_dom_id`,
/// the id the dock's render gives the group's root.
pub(crate) fn toggle_panel_view_target(
    layout: &crate::workspace::workspace::WorkspaceLayout,
    kind: crate::workspace::workspace::PanelKind,
) -> Option<String> {
    if !layout.panel_on_screen(kind) {
        return None;
    }
    let addr = crate::workspace::layout_apply::find_panel(layout, kind)?;
    Some(crate::workspace::test_hook::dock_group_dom_id(addr.group.dock_id.0, addr.group.group_idx))
}

/// The SMALLEST scroll that brings the span `[top, bottom]` inside a
/// scroller's visible span `[view_top, view_bottom]` (all in one coordinate
/// space): 0 when it is already inside; otherwise the delta to add to the
/// scroller's `scrollTop`. A span taller than the view aligns its TOP. This is
/// `block: nearest`'s rule and the Windows shell's (#913,
/// `LayoutWire.ScrollToShow`), kept here as arithmetic so it has native tests.
// Native builds call it only from tests; its caller is the wasm scroller below.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn nearest_scroll_delta(top: f64, bottom: f64, view_top: f64, view_bottom: f64) -> f64 {
    if top >= view_top && bottom <= view_bottom {
        return 0.0;
    }
    if top < view_top || bottom - top > view_bottom - view_top {
        return top - view_top;
    }
    bottom - view_bottom
}

/// Scroll `el` into view by moving ONLY its nearest ancestor a person can
/// scroll (`overflow-y` auto or scroll, with content to scroll), by
/// [`nearest_scroll_delta`]. `Element.scrollIntoView` also moves every other
/// scrollable ancestor, including an `overflow: hidden` one, which a person
/// can never scroll back: measured live (main `c22a0e65`), Window ▸ Layers
/// moved the workspace area under the menubar by 25 px and left the top of
/// every pane cut off.
#[cfg(target_arch = "wasm32")]
fn scroll_into_nearest_scroller(el: &web_sys::Element) {
    let Some(win) = web_sys::window() else { return };
    let mut p = el.parent_element();
    while let Some(sc) = p {
        let oy = win.get_computed_style(&sc).ok().flatten()
            .and_then(|cs| cs.get_property_value("overflow-y").ok())
            .unwrap_or_default();
        if (oy == "auto" || oy == "scroll") && sc.scroll_height() > sc.client_height() {
            let r = el.get_bounding_client_rect();
            let v = sc.get_bounding_client_rect();
            let mut view_top = v.top() + sc.client_top() as f64;
            let mut view_bottom = view_top + sc.client_height() as f64;
            // What a person SEES of the scroller: its client area clipped by
            // every ancestor that clips (overflow other than visible) and by
            // the window. A pane taller than its clipping parent otherwise
            // counts rows below the window as "in view".
            let mut a = sc.parent_element();
            while let Some(anc) = a {
                let clips = win.get_computed_style(&anc).ok().flatten()
                    .and_then(|cs| cs.get_property_value("overflow-y").ok())
                    .is_some_and(|o| o != "visible");
                if clips {
                    let ar = anc.get_bounding_client_rect();
                    let at = ar.top() + anc.client_top() as f64;
                    view_top = view_top.max(at);
                    view_bottom = view_bottom.min(at + anc.client_height() as f64);
                }
                a = anc.parent_element();
            }
            if let Some(h) = win.inner_height().ok().and_then(|h| h.as_f64()) {
                view_top = view_top.max(0.0);
                view_bottom = view_bottom.min(h);
            }
            let d = nearest_scroll_delta(r.top(), r.bottom(), view_top, view_bottom);
            if d != 0.0 {
                sc.set_scroll_top(sc.scroll_top() + d.round() as i32);
            }
            return;
        }
        p = sc.parent_element();
    }
}

/// Scroll the element with this DOM id into its scroll container after the
/// next frame (the render that draws the raised group): the SMALLEST scroll,
/// and none at all when the group is already in view, of the dock's own
/// scroller only ([`scroll_into_nearest_scroller`]).
#[cfg(target_arch = "wasm32")]
fn schedule_scroll_into_view(id: String) {
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;
    let cb = Closure::once(Box::new(move || {
        if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
            if let Some(el) = doc.get_element_by_id(&id) {
                scroll_into_nearest_scroller(&el);
            }
        }
    }) as Box<dyn FnOnce()>);
    if let Some(win) = web_sys::window() {
        let _ = win.request_animation_frame(cb.as_ref().unchecked_ref());
    }
    cb.forget();
}

#[cfg(not(target_arch = "wasm32"))]
fn schedule_scroll_into_view(_id: String) {}

/// Render a tree_view widget showing the live document element tree.
///
/// Reads the active document from AppState and renders each element as
/// an interactive row with visibility, lock, twirl-down, preview, name,
/// and selection indicator. Clicking the eye cycles visibility; clicking
/// the lock toggles lock state.
/// A key on the focused Layers tree, through layers.yaml's `keyboard:` rows
/// (STATUS-jas item 8 class L, step 2b): the chord resolves in the action
/// scope (`resolve_panel_key`) and the row's action is dispatched. `None` when
/// no row binds the chord, so the caller keeps its own default. The returned
/// effects are the dispatch's deferred ones (a Delete's orphan dialog).
pub(crate) fn layers_tree_key(
    st: &mut crate::workspace::app_state::AppState,
    chord: &crate::workspace::resolve_key::KeyChord,
) -> Option<Vec<serde_json::Value>> {
    let ws = crate::interpreter::workspace::Workspace::load()?;
    let panel = ws.data().get("panels")?.get("layers_panel_content")?;
    let ctx = build_appstate_ctx(&serde_json::Map::new(), st);
    let cmd = crate::workspace::resolve_key::resolve_panel_key(panel, chord, &ctx)?;
    Some(dispatch_action(&cmd.action, &cmd.params, st))
}

fn render_tree_view(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 261: the holder and the render scope a row's right-click runs its
    // yaml `secondary_press` in, shared by every row (one clone per render, not per row).
    let row_press_holder = std::rc::Rc::new(el.clone());
    let row_press_scope = std::rc::Rc::new(ctx.clone());
    let id = get_id(el);
    let style = build_style(el, ctx);
    // Row 338: every row's thumbnail is hidden as the spec's `lp_preview` says.
    let preview_hidden = tree_preview_hidden(el);

    // Read search query from AppState (populated by the search input handler)
    let search_query: String = rctx.app.borrow().layers_search_query.to_lowercase();

    // Read isolation stack — if non-empty, only show rows that are descendants
    // of the deepest isolated container.
    let isolation_root: Option<Vec<usize>> = rctx.app.borrow()
        .isolation_stack().last().cloned();

    // Auto-expand ancestors of element-selected paths so selected elements
    // are always visible in the tree (without this, selecting an element
    // on the canvas inside a collapsed group would hide it).
    let first_selected_path: Option<Vec<usize>> = {
        let mut st = rctx.app.borrow_mut();
        let selected_paths: Vec<Vec<usize>> = st.tab()
            .map(|t| {
                let doc = t.model.document();
                let mut paths: Vec<Vec<usize>> = doc.selection.iter().map(|es| es.path.clone()).collect();
                paths.sort();
                paths
            })
            .unwrap_or_default();
        reveal_layers_selection_if_changed(&mut st, &selected_paths);
        selected_paths.into_iter().next()
    };

    // Schedule a scroll-into-view for the first selected row after render
    #[cfg(target_arch = "wasm32")]
    if let Some(ref p) = first_selected_path {
        let row_id = format!("lp_row_{}", p.iter().map(|i| i.to_string()).collect::<Vec<_>>().join("_"));
        spawn(async move {
            // Small delay to let the DOM settle
            if let Some(win) = web_sys::window() {
                if let Some(doc) = win.document() {
                    if let Some(el) = doc.get_element_by_id(&row_id) {
                        scroll_into_nearest_scroller(&el);
                    }
                }
            }
        });
    }
    let _ = &first_selected_path; // suppress unused warning on non-wasm

    // Build flat row list from the live document, and (row 316, 309d) each
    // row's accessible names from the spec's templates over the engine's own
    // row for that path (`tree_row_ax`).
    #[allow(clippy::type_complexity)]
    let (mut rows, row_ax, row_btn_ax): (Vec<TreeRow>, std::collections::HashMap<Vec<usize>, [(Option<&'static str>, Option<String>); 2]>,
                                         std::collections::HashMap<Vec<usize>, [Option<String>; 3]>) = {
        let st = rctx.app.borrow();
        if let Some(tab) = st.tab() {
            let doc = tab.model.document();
            let selected_paths = doc.selected_paths();
            let renaming_path = st.layers_renaming();
            let collapsed_set: TreeHashSet<Vec<usize>> = st.layers_collapsed_paths().into_iter().collect();
            let collapsed_paths = &collapsed_set;
            let panel_selection = st.layers_panel_selection();
            let engine_rows = crate::interpreter::document_views::element_tree(&doc);
            let row_ax = engine_rows.as_array().into_iter().flatten()
                .filter_map(|r| {
                    let path: Vec<usize> = serde_json::from_value(r.get("path")?.clone()).ok()?;
                    Some((path, tree_row_ax(el, Some(r))))
                })
                .collect();
            // Row 343: each row's eye, lock and twirl, named from the spec.
            let row_btn_ax = engine_rows.as_array().into_iter().flatten()
                .filter_map(|r| {
                    let path: Vec<usize> = serde_json::from_value(r.get("path")?.clone()).ok()?;
                    Some((path, tree_row_buttons_ax(el, Some(r))))
                })
                .collect();
            (tree_flatten_layers(&doc.layers, &selected_paths, collapsed_paths, panel_selection, &renaming_path), row_ax, row_btn_ax)
        } else {
            (Vec::new(), Default::default(), Default::default())
        }
    };

    // Apply type filter: hide rows whose element type is in hidden_types.
    // Ancestor containers are preserved so descendants of visible types
    // remain reachable.
    //
    // Each row's type comes from `TreeRow::type_value`, set from the element
    // itself at flatten time. It used to be parsed back out of the row's
    // display name, which stopped working the day every element could be
    // named — see `tree_type_value` for that history.
    // `panel.type_filter` holds the CHECKED types (council 2026-07-30); the
    // keep-computation wants their complement. Empty stays empty -- nothing
    // checked means everything shown, which is the ruling's one exception and
    // the declared default.
    let checked: TreeHashSet<String> = rctx.app.borrow()
        .layers_type_filter.iter().cloned().collect();
    let hidden_types = crate::algorithms::layers_filter::hidden_from_checked(&checked);
    if !hidden_types.is_empty() {
        let keep = tree_type_filter_keep(
            rows.iter().map(|r| (r.path.as_slice(), r.type_value)),
            &hidden_types,
        );
        // Present on its OWN account = its type is checked. Anything else that
        // survived is here only to reach a descendant.
        for r in rows.iter_mut() {
            if hidden_types.contains(r.type_value) {
                r.ancestor_only = true;
            }
        }
        rows.retain(|r| keep.contains(&r.path));
    }

    // Apply isolation filter: keep only rows that are strict descendants of
    // the isolated root (not the root itself).
    if let Some(ref root) = isolation_root {
        rows.retain(|r| r.path.len() > root.len() && r.path.starts_with(root));
        // Decrement depth so isolated content starts at depth 0
        let d = root.len();
        for r in rows.iter_mut() {
            r.depth = r.depth.saturating_sub(d);
        }
    }

    // Apply search filter: keep rows whose name matches, plus their ancestors.
    if !search_query.is_empty() {
        let matching_paths: std::collections::HashSet<Vec<usize>> = rows.iter()
            // ANCESTORS ARE CARRIED, NEVER MATCHED. A row present only to
            // reach a descendant is not a candidate for matching -- otherwise a
            // group named "sunset" would answer a search for "sun" while the
            // type filter says containers are not content, and the artist would
            // see a group row and none of the circles they asked for.
            .filter(|r| !r.ancestor_only
                        && r.display_name.to_lowercase().contains(&search_query))
            .map(|r| r.path.clone())
            .collect();
        // Include all ancestor paths of matching rows
        let mut include: std::collections::HashSet<Vec<usize>> = matching_paths.clone();
        for p in &matching_paths {
            for i in 1..p.len() {
                include.insert(p[..i].to_vec());
            }
        }
        for r in rows.iter_mut() {
            if !matching_paths.contains(&r.path) {
                r.ancestor_only = true;
            }
        }
        rows.retain(|r| include.contains(&r.path));
    }

    let app = rctx.app.clone();
    let mut revision = rctx.revision;
    let btn_style = "width:16px;height:16px;display:flex;align-items:center;justify-content:center;flex-shrink:0;cursor:pointer";

    // Read current context menu state from AppState
    let context_menu_state = rctx.app.borrow().layers_context_menu();

    let kb_app = app.clone();
    let mut kb_rev = revision;
    // Dialog signal for the in-panel Delete/Backspace path: the
    // reference-aware delete intercept in dispatch_action may return a
    // deferred open_dialog effect (delete_layer_orphan_confirm) when the
    // panel delete would orphan live instances; we must apply it here, just
    // as the panel context-menu path does.
    let mut kb_dialog_signal = rctx.dialog_ctx.0;
    let on_keydown = move |evt: Event<KeyboardData>| {
        let key = evt.data().key();
        let a = kb_app.clone();
        // Skip the panel-level shortcuts when an inline rename input
        // is active OR the key event is targeting an editable element
        // (search box, text input). Without this guard, Backspace
        // inside the rename input bubbles up here and runs
        // delete_layer_selection — destroying the layer the user
        // is renaming.
        let active_is_input = {
            #[cfg(target_arch = "wasm32")]
            {
                web_sys::window()
                    .and_then(|w| w.document())
                    .and_then(|d| d.active_element())
                    .map(|el| {
                        let tag = el.tag_name().to_uppercase();
                        matches!(tag.as_str(), "INPUT" | "TEXTAREA" | "SELECT")
                    })
                    .unwrap_or(false)
            }
            #[cfg(not(target_arch = "wasm32"))]
            { false }
        };
        let skip_panel_shortcuts = {
            let st = kb_app.borrow();
            st.layers_renaming().is_some()
        } || active_is_input;
        if skip_panel_shortcuts {
            return;
        }
        // Escape cancels a row drag in progress first (LYR-131): the drag is
        // the host's own gesture state, which no YAML row can see.
        if matches!(key, dioxus::prelude::Key::Escape) {
            let mut st = kb_app.borrow_mut();
            if st.layers_drag_source.is_some() || st.layers_drag_target.is_some() {
                st.layers_drag_source = None;
                st.layers_drag_target = None;
                drop(st);
                kb_rev += 1;
                return;
            }
        }
        // Every other key runs layers.yaml's `keyboard:` rows (STATUS-jas item 8
        // class L, step 2b): the arrows, Delete/Backspace, F2, Enter, Escape,
        // and Ctrl/Command+A (`layers_select_all`, which ran natively until its
        // effects were written: the visible rows, scoped to an isolation).
        // The Mac's Command is the vocabulary's Ctrl. A key no row binds does
        // nothing here, as before.
        let name = match &key {
            dioxus::prelude::Key::ArrowUp => "ArrowUp".to_string(),
            dioxus::prelude::Key::ArrowDown => "ArrowDown".to_string(),
            dioxus::prelude::Key::ArrowLeft => "ArrowLeft".to_string(),
            dioxus::prelude::Key::ArrowRight => "ArrowRight".to_string(),
            dioxus::prelude::Key::Delete => "Delete".to_string(),
            dioxus::prelude::Key::Backspace => "Backspace".to_string(),
            dioxus::prelude::Key::Enter => "Enter".to_string(),
            dioxus::prelude::Key::Escape => "Escape".to_string(),
            dioxus::prelude::Key::F2 => "F2".to_string(),
            dioxus::prelude::Key::Character(c) => c.clone(),
            _ => return,
        };
        let mods = evt.data().modifiers();
        let chord = crate::workspace::resolve_key::KeyChord::new(
            &name, mods.ctrl() || mods.meta(), mods.shift(), mods.alt(), false);
        spawn(async move {
            let deferred = {
                let mut st = a.borrow_mut();
                layers_tree_key(&mut st, &chord)
            };
            let Some(deferred) = deferred else { return };
            // A Delete that would orphan live instances defers its confirm
            // dialog (delete_layer_orphan_confirm); open it now the borrow is
            // released, as the panel context menu does.
            apply_deferred_dialog_effects(&deferred, &a, &mut kb_dialog_signal);
            // F2 / Enter started a rename: focus its input.
            let renaming = a.borrow().layers_renaming();
            if let Some(path) = renaming {
                schedule_focus_rename_input(&path);
            }
            kb_rev += 1;
        });
    };

    rsx! {
        div {
            id: "{id}",
            style: "display:flex;flex-direction:column;flex:1;min-height:0;outline:none;{style}",
            tabindex: 0,
            onkeydown: on_keydown,

            // Row 210: no breadcrumb of its own. The declared `lp_breadcrumb`
            // (layers.yaml) draws above the tree in isolation, now that the
            // body's render scope carries the model-held stack
            // (`dock_panel::live_panel_state_table`), as on the Mac.

            div {
                style: "overflow-y:auto;flex:1;min-height:0;",
            for row in rows.iter() {
                {
                    let indent_px = row.depth * 16;
                    let indent_style = format!("width:{}px;flex-shrink:0;display:inline-block", indent_px);
                    let name_color = if row.is_named { "var(--jas-text,#ccc)" } else { "var(--jas-text-dim,#999)" };
                    // A row carried only to reach a descendant is SCAFFOLDING,
                    // not content -- ruled 2026-07-30, and the convention
                    // layers.yaml has declared since April ("ancestor nodes ...
                    // are shown to preserve tree context but are DIMMED",
                    // `opacity: if node.search_ancestor_only then 0.5 else 1.0`).
                    // That bind has never executed in any port: the native
                    // trees do not read `lp_tree`'s row template (`do`), and the
                    // plan's expansion (item 38) binds no search state yet.
                    let row_opacity = if row.ancestor_only { "0.5" } else { "1.0" };
                    let name_style = format!("flex:1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;min-width:0;color:{name_color};opacity:{row_opacity}");
                    let sq_bg = if row.is_selected { &row.layer_color } else { "transparent" };
                    let sq_style = format!("width:12px;height:12px;border-width:1px; border-style:solid; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);flex-shrink:0;background:{sq_bg}");
                    let eye_svg = row.eye_icon_svg.clone();
                    let lock_svg = row.lock_icon_svg.clone();
                    let twirl_svg = row.twirl_svg.clone();

                    // Click handlers
                    let eye_path = row.path.clone();
                    let eye_app = app.clone();
                    let mut eye_rev = revision;
                    let on_eye_click = move |evt: Event<MouseData>| {
                        evt.stop_propagation();
                        let p = eye_path.clone();
                        let a = eye_app.clone();
                        let alt = evt.data().modifiers().alt();
                        spawn(async move {
                            // Both clicks run their YAML (STATUS-jas item 8): Option-click
                            // is `solo_element_visibility` (the siblings' saved
                            // visibilities live in the panel's `solo_path`/`solo_saved`),
                            // and a plain click is `cycle_element_visibility`, which
                            // also discards a pending solo.
                            let action = if alt { "solo_element_visibility" } else { "cycle_element_visibility" };
                            let mut params = serde_json::Map::new();
                            params.insert("path".into(), serde_json::json!({"__path__": p}));
                            let _ = dispatch_action(action, &params, &mut a.borrow_mut());
                            eye_rev += 1;
                        });
                    };

                    let lock_path = row.path.clone();
                    let lock_app = app.clone();
                    let mut lock_rev = revision;
                    let on_lock_click = move |evt: Event<MouseData>| {
                        evt.stop_propagation();
                        let p = lock_path.clone();
                        let a = lock_app.clone();
                        spawn(async move {
                            let mut st = a.borrow_mut();
                            // The whole save/restore dance that used to stand
                            // here went with materialization
                            // (transcripts/LAYER_STRUCTURE.md §13): a lock now
                            // writes ONE flag and reaches the contents by
                            // inheritance, so there is nothing to remember.
                            if let Some(tab) = st.tab_mut() {
                                tab.model.begin_txn();
                                // One transform -> one commit, so the whole lock
                                // toggle is a single undo step / one index update.
                                let doc = tab.model.document().toggling_element_lock(&p);
                                tab.model.set_document(doc);
                                tab.model.commit_txn();
                            }
                            lock_rev += 1;
                        });
                    };

                    let sel_path = row.path.clone();
                    let sel_app = app.clone();
                    let mut sel_rev = revision;
                    let on_select_click = move |evt: Event<MouseData>| {
                        evt.stop_propagation();
                        let p = sel_path.clone();
                        let a = sel_app.clone();
                        let meta = evt.data().modifiers().meta();
                        spawn(async move {
                            use crate::document::document::ElementSelection;

                            /// Collect all descendant paths of a container element.
                            fn collect_descendants(
                                elem: &crate::geometry::element::Element,
                                path: &[usize],
                                out: &mut Vec<Vec<usize>>,
                            ) {
                                if let Some(children) = elem.children() {
                                    for (i, child) in children.iter().enumerate() {
                                        let mut child_path = path.to_vec();
                                        child_path.push(i);
                                        out.push(child_path.clone());
                                        collect_descendants(child, &child_path, out);
                                    }
                                }
                            }

                            let mut st = a.borrow_mut();
                            if let Some(tab) = st.tab_mut() {
                                let mut doc = tab.model.document().clone();
                                // Build the list of paths to select: the element itself
                                // plus all descendants if it's a container.
                                let mut paths_to_select = vec![p.clone()];
                                if let Some(elem) = doc.get_element(&p) {
                                    if elem.is_group_or_layer() {
                                        collect_descendants(elem, &p, &mut paths_to_select);
                                    }
                                }
                                if meta {
                                    // Cmd-click: toggle all paths in/out of selection
                                    let any_selected = paths_to_select.iter()
                                        .any(|pp| doc.selection.iter().any(|es| &es.path == pp));
                                    if any_selected {
                                        let path_set: std::collections::HashSet<&Vec<usize>> =
                                            paths_to_select.iter().collect();
                                        doc.selection.retain(|es| !path_set.contains(&es.path));
                                    } else {
                                        for pp in paths_to_select {
                                            if !doc.selection.iter().any(|es| es.path == pp) {
                                                doc.selection.push(ElementSelection::all(pp));
                                            }
                                        }
                                    }
                                } else {
                                    // Click: select these elements, deselect all others
                                    doc.selection = paths_to_select.into_iter()
                                        .map(ElementSelection::all)
                                        .collect();
                                }
                                tab.model.set_document_unbracketed(
                                    doc,
                                    crate::document::model::NonUndoableIntent::Selection,
                                );
                            }
                            sel_rev += 1;
                        });
                    };

                    let row_path = row.path.clone();
                    let row_app = app.clone();
                    let mut row_rev = revision;
                    // Measured 11-13 on main: a row selected and then left kept its
                    // highlight, because the restore brought it back (row 121).
                    let row_bg = if row.is_panel_selected {
                        "background:rgba(51,122,183,0.4);"
                    } else {
                        "background-color:transparent;"
                    };
                    // Snapshot the current rows' ordered paths for shift-range selection
                    let row_all_paths: Vec<Vec<usize>> = rows.iter().map(|r| r.path.clone()).collect();
                    let on_row_click = move |evt: Event<MouseData>| {
                        let p = row_path.clone();
                        let a = row_app.clone();
                        // Accept either Cmd (macOS) or Ctrl (Windows /
                        // Linux) for the toggle gesture; mirrors the
                        // pattern used elsewhere in this file.
                        let meta = evt.data().modifiers().meta()
                            || evt.data().modifiers().ctrl();
                        let shift = evt.data().modifiers().shift();
                        let all_paths = row_all_paths.clone();
                        spawn(async move {
                            let mut st = a.borrow_mut();
                            if shift && !st.layers_panel_selection().is_empty() {
                                // Range-select in visual order from the last panel-selected
                                // to the clicked row.
                                let anchor = st.layers_panel_selection().last().unwrap().clone();
                                let anchor_idx = all_paths.iter().position(|pp| *pp == anchor);
                                let clicked_idx = all_paths.iter().position(|pp| *pp == p);
                                if let (Some(a_idx), Some(c_idx)) = (anchor_idx, clicked_idx) {
                                    let (lo, hi) = if a_idx <= c_idx { (a_idx, c_idx) } else { (c_idx, a_idx) };
                                    if let Some(sel) = st.panel_selections_mut() {
                                        sel.layers = all_paths[lo..=hi].to_vec();
                                    }
                                }
                            } else if meta {
                                if let Some(sel) = st.panel_selections_mut() {
                                    if let Some(idx) = sel.layers.iter().position(|pp| *pp == p) {
                                        sel.layers.remove(idx);
                                    } else {
                                        sel.layers.push(p);
                                    }
                                }
                            } else if let Some(sel) = st.panel_selections_mut() {
                                sel.layers = vec![p];
                            }
                            if let Some(v) = st.panel_view_mut() {
                                v.layers_context_menu = None;
                            }
                            // Sync doc.selected_layer to the top-level
                            // ancestor of the most-recently selected
                            // panel row. Controller::add_element appends
                            // new shapes into doc.selected_layer, so this
                            // makes "draw a rect" land in the layer the
                            // user just clicked.
                            if let Some(last) = st.layers_panel_selection().last().cloned() {
                                if let Some(layer_idx) = last.first().copied() {
                                    if let Some(tab) = st.tab_mut() {
                                        let mut new_doc = tab.model.document().clone();
                                        if layer_idx < new_doc.layers.len() {
                                            new_doc.selected_layer = layer_idx;
                                            // UNBRACKETED, and that is the whole
                                            // point: syncing selected_layer is a
                                            // selection-adjacent write, not an
                                            // undoable edit -- clicking a Layers
                                            // row must not cost an undo step.
                                            //
                                            // This called `set_document` from
                                            // 2026-05-01, when that was legal.
                                            // The OP_LOG consolidation added the
                                            // in_txn debug_assert on 2026-06-19
                                            // and did not sweep the existing
                                            // callers, so from that day a click
                                            // on any Layers row PANICKED a debug
                                            // build. Every neighbouring write in
                                            // this panel (eye, lock, twirl,
                                            // visibility, selection) is properly
                                            // bracketed with begin_txn/commit_txn
                                            // -- this was the only stray one.
                                            //
                                            // It is a debug_assert, so release
                                            // falls through to the self-bracketing
                                            // path and CI never saw it. Only a
                                            // human clicking a `dx serve` build
                                            // could find it, and JYH did.
                                            tab.model.set_document_unbracketed(
                                                new_doc,
                                                crate::document::model::NonUndoableIntent::ActiveLayer,
                                            );
                                        }
                                    }
                                }
                            }
                            // RELEASE THE APPSTATE BORROW BEFORE THE SIGNAL
                            // WRITE. `row_rev += 1` re-renders, and the render
                            // reads AppState -- so bumping it while `st` is
                            // still alive is a re-entrant borrow. JYH hit it by
                            // clicking a Layers row: it surfaced twice with
                            // different faces, `RefCell already borrowed` at
                            // the canvas act closure (app.rs:576) and inside
                            // dioxus-core's own listener dispatch
                            // (events.rs:665, where it borrows the callback to
                            // invoke it). One cause, two symptoms.
                            //
                            // The breadcrumb handler that sat a few lines up
                            // (removed by row 210) was correct by accident of style -- it writes
                            // `a.borrow_mut().field = x;`, whose temporary drops
                            // at the semicolon, and only then bumps its signal.
                            //
                            // This handler is the one that reproduces, and the
                            // likely reason it is this one is the DOCUMENT write
                            // above (`tab.model.set_document`): the other sites
                            // holding a borrow across their signal write touch
                            // panel state only.
                            drop(st);
                            row_rev += 1;
                        });
                    };

                    // Right-click: the row's yaml `secondary_press` decides the
                    // selection (row 261; layers.yaml), then the menu opens at the cursor.
                    let ctx_path = row.path.clone();
                    let ctx_app = app.clone();
                    let ctx_holder = row_press_holder.clone();
                    let ctx_scope = row_press_scope.clone();
                    let mut ctx_rev = revision;
                    let on_row_contextmenu = move |evt: Event<MouseData>| {
                        evt.stop_propagation();
                        evt.prevent_default();
                        let coords = evt.data().client_coordinates();
                        let p = ctx_path.clone();
                        let a = ctx_app.clone();
                        let (holder, scope) = (ctx_holder.clone(), ctx_scope.clone());
                        spawn(async move {
                            let mut st = a.borrow_mut();
                            let _ = layers_row_secondary_press(&holder, &scope, &p, &mut st);
                            if let Some(v) = st.panel_view_mut() {
                                v.layers_context_menu = Some((coords.x, coords.y, p));
                            }
                            ctx_rev += 1;
                        });
                    };

                    // Drag handlers
                    let drag_down_path = row.path.clone();
                    let drag_down_app = app.clone();
                    let drag_down_selected = row.is_panel_selected;
                    let on_mousedown = move |evt: Event<MouseData>| {
                        if drag_down_selected {
                            evt.stop_propagation();
                            let a = drag_down_app.clone();
                            let p = drag_down_path.clone();
                            spawn(async move {
                                // Track the press row in BOTH source
                                // and target. on_mouseenter overwrites
                                // target to the new row when the mouse
                                // crosses into a different row; if no
                                // mouseenter fires (a pure click), the
                                // target stays equal to source and
                                // on_mouseup treats it as a no-drag.
                                let mut st = a.borrow_mut();
                                st.layers_drag_target = Some(p.clone());
                                st.layers_drag_source = Some(p);
                            });
                        }
                    };

                    let drag_enter_path = row.path.clone();
                    let drag_enter_app = app.clone();
                    let mut drag_enter_rev = revision;
                    let drag_enter_is_container = row.is_container;
                    let drag_enter_is_collapsed = row.is_collapsed;
                    let on_mouseenter = move |_: Event<MouseData>| {
                        let a = drag_enter_app.clone();
                        let p = drag_enter_path.clone();
                        let is_container = drag_enter_is_container;
                        let is_collapsed = drag_enter_is_collapsed;
                        spawn(async move {
                            let mut st = a.borrow_mut();
                            if st.layers_drag_target.is_some() {
                                st.layers_drag_target = Some(p.clone());
                                drag_enter_rev += 1;
                            } else {
                                return;
                            }
                            drop(st);

                            // If hovering a collapsed container during drag, schedule
                            // an auto-expand after 500ms of continuous hover.
                            if is_container && is_collapsed {
                                #[cfg(target_arch = "wasm32")]
                                {
                                    use wasm_bindgen::prelude::*;
                                    use wasm_bindgen::JsCast;
                                    let a_for_cb = a.clone();
                                    let p_for_cb = p.clone();
                                    let mut rev_for_cb = drag_enter_rev;
                                    let cb = Closure::once(move || {
                                        let mut st = a_for_cb.borrow_mut();
                                        // Only expand if still hovering the same row during drag
                                        if st.layers_drag_target.as_ref() == Some(&p_for_cb) {
                                            if let Some(v) = st.panel_view_mut() {
                                                v.layers_collapsed.remove(&p_for_cb);
                                            }
                                            rev_for_cb += 1;
                                        }
                                    });
                                    if let Some(win) = web_sys::window() {
                                        let _ = win.set_timeout_with_callback_and_timeout_and_arguments_0(
                                            cb.as_ref().unchecked_ref(),
                                            500,
                                        );
                                        cb.forget();
                                    }
                                }
                            }
                        });
                    };

                    let drag_up_path = row.path.clone();
                    let drag_up_app = app.clone();
                    let mut drag_up_rev = revision;
                    let on_mouseup = move |_: Event<MouseData>| {
                        let a = drag_up_app.clone();
                        let target = drag_up_path.clone();
                        spawn(async move {
                            let mut st = a.borrow_mut();
                            // Bail out if target == source: that means
                            // the mouse never crossed into a different
                            // row between mousedown and mouseup — it
                            // was a click, not a drag. Without this,
                            // a Cmd-click on an already-selected row
                            // would invoke the drag-and-drop reorder
                            // path and silently move siblings around.
                            let source = st.layers_drag_source.take();
                            let drag_target = st.layers_drag_target.take();
                            let true_drag = matches!(
                                (&source, &drag_target),
                                (Some(s), Some(t)) if s != t,
                            );
                            if true_drag {
                                // Move all panel-selected elements to a position
                                // determined by the target row.
                                let sources = st.layers_panel_selection().to_vec();
                                let search_active = !st.layers_search_query.is_empty();
                                // Determine drop semantics based on target type AND
                                // whether any source is a Layer (Layers always sibling-
                                // insert because they can't nest inside containers):
                                //   - non-Layer source + container target: drop INTO
                                //     the container as the first child.
                                //   - Layer source, OR leaf target: sibling-insert at
                                //     target's index in its parent.
                                let (effective_parent, insert_index, target_is_container) = {
                                    let is_container = st.tab()
                                        .and_then(|t| t.model.document().get_element(&target))
                                        .map(|e| e.is_group_or_layer())
                                        .unwrap_or(false);
                                    let any_source_is_layer = st.tab()
                                        .map(|t| {
                                            let doc = t.model.document();
                                            sources.iter().any(|s| {
                                                doc.get_element(s)
                                                    .map(|e| e.is_layer()).unwrap_or(false)
                                            })
                                        })
                                        .unwrap_or(false);
                                    if is_container && !any_source_is_layer {
                                        // Container drop: indicator sits just below
                                        // the row header; visually the new child
                                        // appears at the top of the container's
                                        // children. Children render in reverse doc
                                        // order, so visually-top corresponds to the
                                        // LAST index in the document children list.
                                        let child_count = st.tab()
                                            .and_then(|t| t.model.document().get_element(&target))
                                            .and_then(|e| e.children().map(|c| c.len()))
                                            .unwrap_or(0);
                                        (target.clone(), child_count, true)
                                    } else {
                                        // split_last avoids the len()-1 underflow /
                                        // last().unwrap() panic on an empty path. `target`
                                        // is a non-empty layer-row path today, so the None
                                        // arm is defensive (no parent -> root, no-op idx).
                                        match target.split_last() {
                                            Some((&idx, parent)) => (parent.to_vec(), idx, false),
                                            None => (Vec::new(), 0, false),
                                        }
                                    }
                                };
                                let allowed = {
                                    if search_active {
                                        // Reject reorder while a search filter is active —
                                        // the visible row set is a non-contiguous subset
                                        // of the document. Per LYR-103.
                                        false
                                    } else if sources.is_empty() || sources.contains(&target) {
                                        false
                                    } else if let Some(tab) = st.tab() {
                                        let doc = tab.model.document();
                                        // Check: no source is an ancestor of target.
                                        let no_cycle = !sources.iter().any(|src| {
                                            target.len() >= src.len() && target.starts_with(src)
                                        });
                                        // Check: effective parent isn't locked (i.e.,
                                        // can't add a child to a locked container).
                                        let parent_unlocked = if effective_parent.is_empty() {
                                            true
                                        } else {
                                            doc.get_element(&effective_parent)
                                                .map(|e| !e.locked())
                                                .unwrap_or(true)
                                        };
                                        // Check: layers can only live at the top level.
                                        // Reject if any source is a Layer and the
                                        // effective parent isn't the doc root. Per
                                        // LYR-122 (Layer into Group) + LYR-123 (Layer
                                        // into Layer body).
                                        let any_source_is_layer = sources.iter().any(|s| {
                                            doc.get_element(s)
                                                .map(|e| e.is_layer()).unwrap_or(false)
                                        });
                                        let layer_constraint_ok = !any_source_is_layer
                                            || effective_parent.is_empty();
                                        // Reject sibling-insert into top-level position
                                        // for non-Layer sources: top-level slots are
                                        // for layers only. (target_is_container=false +
                                        // effective_parent.is_empty() = trying to drop
                                        // a non-Layer at top-level next to a layer.)
                                        let non_layer_top_ok = if !target_is_container
                                            && effective_parent.is_empty()
                                        {
                                            // The only top-level non-container case is
                                            // "drop on a layer's child but somehow at
                                            // top level" — which can't happen. Permit.
                                            true
                                        } else if target_is_container && effective_parent.is_empty() {
                                            // target is a top-level Layer; non-Layer
                                            // sources will drop INTO it (handled above).
                                            true
                                        } else { true };
                                        no_cycle && parent_unlocked
                                            && layer_constraint_ok && non_layer_top_ok
                                    } else {
                                        false
                                    }
                                };
                                if allowed {
                                    let new_paths = if let Some(tab) = st.tab_mut() {
                                        tab.model.begin_txn();
                                        // Build insert path: effective_parent + insert_index.
                                        // The edits, and the canvas selection carried
                                        // through them (row 307), are layers_drop's.
                                        let mut insert_path = effective_parent.clone();
                                        insert_path.push(insert_index);
                                        let (doc, new_paths) = crate::document::layers_drop::dropped(
                                            tab.model.document(), &sources, &insert_path);
                                        tab.model.set_document(doc);
                                        tab.model.commit_txn();
                                        Some(new_paths)
                                    } else {
                                        None
                                    };
                                    if let (Some(new_paths), Some(sel)) = (new_paths, st.panel_selections_mut()) {
                                        sel.layers = new_paths;
                                    }
                                } else if let Some(sel) = st.panel_selections_mut() {
                                    sel.layers.clear();
                                }
                            }
                            drag_up_rev += 1;
                        });
                    };

                    // Drop indicator. The line position signals where the
                    // dropped row will land:
                    //   - Container target (Group / Layer): indicator appears
                    //     just BELOW the row, signalling "drop into as the
                    //     first child" (visually the new row appears just
                    //     below the container's header, indented).
                    //   - Leaf target: indicator appears at the TOP of the
                    //     row, signalling "insert above as a sibling".
                    // (Layer source on Layer target is a sibling reorder,
                    // also drawn as a top-border per the leaf rule below.)
                    let is_drag_target = {
                        let st = rctx.app.borrow();
                        st.layers_drag_target.as_ref() == Some(&row.path) &&
                        !st.layers_panel_selection().contains(&row.path)
                    };
                    let drop_indicator = if is_drag_target {
                        let st = rctx.app.borrow();
                        let any_source_is_layer = st.tab()
                            .map(|t| {
                                let doc = t.model.document();
                                st.layers_panel_selection().iter().any(|s| {
                                    doc.get_element(s)
                                        .map(|e| e.is_layer()).unwrap_or(false)
                                })
                            })
                            .unwrap_or(false);
                        // Each state sets BOTH sides: a side absent from the new
                        // style is RESTORED by dioxus's style update (row 120), so
                        // an indicator left unset would stay drawn.
                        if row.is_container && !any_source_is_layer {
                            "border-top-width:0; border-bottom-width:2px; border-bottom-style:solid; border-bottom-color:var(--jas-accent,#3a7bd5);"
                        } else {
                            "border-bottom-width:0; border-top-width:2px; border-top-style:solid; border-top-color:var(--jas-accent,#3a7bd5);"
                        }
                    } else {
                        "border-top-width:0; border-bottom-width:0;"
                    };

                    let row_dom_id = format!("lp_row_{}", row.path.iter().map(|i| i.to_string()).collect::<Vec<_>>().join("_"));
                    // Row 316 (309d): the row's and its select square's
                    // accessible names, from the spec (`tree_row_ax`).
                    let [(row_role, row_name), (sq_role, sq_name)] =
                        row_ax.get(&row.path).cloned().unwrap_or_default();
                    // Row 343: a named eye, lock or twirl is a button whose
                    // icon is hidden; an unnamed one stays as it was.
                    let [eye_name, lock_name, twirl_name] =
                        row_btn_ax.get(&row.path).cloned().unwrap_or_default();
                    let eye_role = eye_name.as_ref().map(|_| "button");
                    let lock_role = lock_name.as_ref().map(|_| "button");
                    let twirl_role = twirl_name.as_ref().map(|_| "button");
                    // Row 347: each named one is a keyboard control too, by
                    // its own id (never `lp_row_`-prefixed: that prefix is
                    // the row's, and readers count rows by it).
                    let btn_key = row.path.iter().map(|i| i.to_string()).collect::<Vec<_>>().join("_");
                    let eye_dom_id = format!("lp_tree_eye_{btn_key}");
                    let lock_dom_id = format!("lp_tree_lock_{btn_key}");
                    let twirl_dom_id = format!("lp_tree_twirl_{btn_key}");
                    // Row-level double-click: enter isolation mode for
                    // container rows (Layer / Group). Per LYR-182. The
                    // name span has its own dblclick handler that stops
                    // propagation so it triggers rename instead.
                    let dblclick_path = row.path.clone();
                    let dblclick_app = app.clone();
                    let mut dblclick_rev = revision;
                    let dblclick_is_container = row.is_container;
                    let on_row_dblclick = move |_: Event<MouseData>| {
                        if !dblclick_is_container {
                            return;
                        }
                        let p = dblclick_path.clone();
                        let a = dblclick_app.clone();
                        spawn(async move {
                            let mut st = a.borrow_mut();
                            // Make the target container the panel selection
                            // so enter_isolation_mode resolves to it.
                            if let Some(sel) = st.panel_selections_mut() {
                                sel.layers = vec![p];
                            }
                            let params = serde_json::Map::new();
                            dispatch_action("enter_isolation_mode", &params, &mut st);
                            dblclick_rev += 1;
                        });
                    };
                    rsx! {
                        div {
                            id: "{row_dom_id}",
                            style: "display:flex;align-items:center;height:24px;padding:0 4px;gap:2px;font-size:11px;color:var(--jas-text,#ccc);cursor:default;user-select:none;{row_bg}{drop_indicator}",
                            role: row_role,
                            "aria-label": row_name,
                            onclick: on_row_click,
                            oncontextmenu: on_row_contextmenu,
                            onmousedown: on_mousedown,
                            onmouseenter: on_mouseenter,
                            onmouseup: on_mouseup,
                            ondoubleclick: on_row_dblclick,
                            // Indent
                            span { style: "{indent_style}" }
                            // Eye button
                            div {
                                id: "{eye_dom_id}",
                                class: eye_role.map(|_| "jas-focusable"),
                                tabindex: eye_role.map(|_| "0"),
                                style: "{btn_style}",
                                role: eye_role,
                                "aria-label": eye_name,
                                onclick: on_eye_click,
                                onkeydown: activate_on_enter_or_space(eye_dom_id.clone()),
                                div { "aria-hidden": eye_role.map(|_| "true"), style: "width:100%;height:100%", dangerous_inner_html: "{eye_svg}" }
                            }
                            // Lock button
                            div {
                                id: "{lock_dom_id}",
                                class: lock_role.map(|_| "jas-focusable"),
                                tabindex: lock_role.map(|_| "0"),
                                style: "{btn_style}",
                                role: lock_role,
                                "aria-label": lock_name,
                                onclick: on_lock_click,
                                onkeydown: activate_on_enter_or_space(lock_dom_id.clone()),
                                div { "aria-hidden": lock_role.map(|_| "true"), style: "width:100%;height:100%", dangerous_inner_html: "{lock_svg}" }
                            }
                            // Twirl or gap
                            if row.is_container {
                                {
                                    let twirl_path = row.path.clone();
                                    let twirl_app = app.clone();
                                    let mut twirl_rev = revision;
                                    rsx! {
                                        div {
                                            id: "{twirl_dom_id}",
                                            class: twirl_role.map(|_| "jas-focusable"),
                                            tabindex: twirl_role.map(|_| "0"),
                                            style: "{btn_style}",
                                            role: twirl_role,
                                            "aria-label": twirl_name.clone(),
                                            onkeydown: activate_on_enter_or_space(twirl_dom_id.clone()),
                                            onclick: move |evt: Event<MouseData>| {
                                                evt.stop_propagation();
                                                let p = twirl_path.clone();
                                                let a = twirl_app.clone();
                                                spawn(async move {
                                                    let mut st = a.borrow_mut();
                                                    if let Some(v) = st.panel_view_mut() {
                                                        if v.layers_collapsed.contains(&p) {
                                                            v.layers_collapsed.remove(&p);
                                                        } else {
                                                            v.layers_collapsed.insert(p);
                                                        }
                                                    }
                                                    twirl_rev += 1;
                                                });
                                            },
                                            div { "aria-hidden": twirl_role.map(|_| "true"), style: "width:100%;height:100%", dangerous_inner_html: "{twirl_svg}" }
                                        }
                                    }
                                }
                            } else {
                                div { style: "width:16px;flex-shrink:0" }
                            }
                            // Preview thumbnail — fitted SVG of the element.
                            // Row 338: hidden as the spec's `lp_preview` says.
                            {
                                let preview_svg = row.preview_svg.clone();
                                rsx! {
                                    div {
                                        "aria-hidden": preview_hidden,
                                        style: "width:24px;height:24px;background:#fff;border-width:1px; border-style:solid; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);border-radius:1px;flex-shrink:0;overflow:hidden;",
                                        dangerous_inner_html: "{preview_svg}",
                                    }
                                }
                            }
                            // Name — inline input when renaming, otherwise span with double-click
                            if row.is_renaming {
                                {
                                    let confirm_path = row.path.clone();
                                    let confirm_app = app.clone();
                                    let mut confirm_rev = revision;
                                    let blur_path = row.path.clone();
                                    let blur_app = app.clone();
                                    let mut blur_rev = revision;
                                    let cancel_app = app.clone();
                                    let mut cancel_rev = revision;
                                    let initial_name = if row.is_named { row.display_name.clone() } else { String::new() };
                                    let input_id = format!(
                                        "lp_rename_{}",
                                        row.path.iter().map(|i| i.to_string())
                                            .collect::<Vec<_>>().join("_"),
                                    );
                                    let confirm_initial = initial_name.clone();
                                    let blur_initial = initial_name.clone();
                                    rsx! {
                                        input {
                                            id: "{input_id}",
                                            r#type: "text",
                                            value: "{initial_name}",
                                            style: "flex:1;font-size:11px;background-color:var(--jas-input-bg,#333);color:var(--jas-text,#ccc);border-width:1px; border-style:solid; border-top-color:var(--jas-accent,#3a7bd5); border-right-color:var(--jas-accent,#3a7bd5); border-bottom-color:var(--jas-accent,#3a7bd5); border-left-color:var(--jas-accent,#3a7bd5);outline:none;padding:0 2px;min-width:0",
                                            autofocus: true,
                                            // The draft, on every target: the commit reads it
                                            // rather than the DOM, which a non-wasm build cannot.
                                            oninput: {
                                                let a = confirm_app.clone();
                                                move |evt: Event<FormData>| {
                                                    if let Some(v) = a.borrow_mut().panel_view_mut() {
                                                        v.layers_rename_draft = Some(evt.value());
                                                    }
                                                }
                                            },
                                            onkeydown: move |evt: Event<KeyboardData>| {
                                                let key = evt.data().key();
                                                if key == dioxus::prelude::Key::Enter {
                                                    let p = confirm_path.clone();
                                                    let a = confirm_app.clone();
                                                    let initial = confirm_initial.clone();
                                                    spawn(async move {
                                                        commit_layer_rename(&mut a.borrow_mut(), &p, &initial);
                                                        confirm_rev += 1;
                                                    });
                                                } else if key == dioxus::prelude::Key::Escape {
                                                    let a = cancel_app.clone();
                                                    spawn(async move {
                                                        let mut st = a.borrow_mut();
                                                        if let Some(v) = st.panel_view_mut() {
                                                            v.layers_renaming = None;
                                                            v.layers_rename_draft = None;
                                                        }
                                                        cancel_rev += 1;
                                                    });
                                                }
                                            },
                                            // Blur (focus loss) commits like Enter, per LYR-073,
                                            // through the same helper (it commits only while this
                                            // row is still the one being renamed).
                                            onblur: move |_: Event<FocusData>| {
                                                let p = blur_path.clone();
                                                let a = blur_app.clone();
                                                let initial = blur_initial.clone();
                                                spawn(async move {
                                                    commit_layer_rename(&mut a.borrow_mut(), &p, &initial);
                                                    blur_rev += 1;
                                                });
                                            },
                                        }
                                    }
                                }
                            } else {
                                {
                                    let name_path = row.path.clone();
                                    let name_app = app.clone();
                                    let mut name_rev = revision;
                                    // Any element row can be renamed — common.name backs
                                    // the persistence (LYR-091). Was layer-only before
                                    // common.name landed.
                                    let can_rename = true;
                                    rsx! {
                                        span {
                                            style: "{name_style}",
                                            ondoubleclick: move |evt: Event<MouseData>| {
                                                // Stop propagation so the row-level
                                                // dblclick (which enters isolation) does
                                                // not also fire and immediately overwrite
                                                // the rename state.
                                                evt.stop_propagation();
                                                if can_rename {
                                                    let p = name_path.clone();
                                                    let a = name_app.clone();
                                                    spawn(async move {
                                                        if let Some(v) = a.borrow_mut().panel_view_mut() {
                                                            v.layers_renaming = Some(p.clone());
                                                        }
                                                        name_rev += 1;
                                                        schedule_focus_rename_input(&p);
                                                    });
                                                }
                                            },
                                            "{row.display_name}"
                                        }
                                    }
                                }
                            }
                            // Select square
                            div {
                                style: "{sq_style};cursor:pointer",
                                role: sq_role,
                                "aria-label": sq_name,
                                onclick: on_select_click,
                            }
                        }
                    }
                }
            }
            } // close inner scrolling div
            // Context menu overlay
            if let Some((cx, cy, cpath)) = context_menu_state.clone() {
                {
                    // Row 141 part 3 (web half): the entries are layers.yaml's
                    // `context_menu:` in the right-clicked row's scope.
                    let (entries, row_scope) = layers_row_menu(el, ctx, &cpath).unwrap_or_default();
                    // Row 269: kept inside the viewport (row_menu_origin).
                    #[cfg(target_arch = "wasm32")]
                    let (cx, cy) = {
                        let (w, h) = row_menu_size(&entries);
                        let win = web_sys::window();
                        let dim = |v: Option<Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>>| v.and_then(|r| r.ok()).and_then(|v| v.as_f64());
                        match (dim(win.as_ref().map(|w| w.inner_width())), dim(win.as_ref().map(|w| w.inner_height()))) {
                            (Some(vw), Some(vh)) => row_menu_origin(cx, cy, w, h, vw, vh),
                            _ => (cx, cy),
                        }
                    };
                    let menu_style = format!(
                        "position:fixed;left:{}px;top:{}px;background-color:var(--jas-pane-bg,#2a2a2a);border-width:1px; border-style:solid; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);border-radius:2px;padding:2px 0;min-width:160px;z-index:10000;box-shadow:0 2px 8px rgba(0,0,0,0.5);",
                        cx, cy
                    );
                    let item_style = "padding:4px 12px;font-size:11px;color:var(--jas-text,#ccc);cursor:pointer;";
                    let item_style_disabled = "padding:4px 12px;font-size:11px;color:var(--jas-text-dim,#777);";

                    let close_app1 = app.clone();
                    let mut close_rev1 = revision;
                    let close_app2 = app.clone();
                    let mut close_rev2 = revision;

                    let mut ctx_dialog_signal = rctx.dialog_ctx.0;
                    let do_action = |action: String, params: serde_json::Map<String, serde_json::Value>| {
                        let a = app.clone();
                        let mut r = revision;
                        let scope = row_scope.clone();
                        move |_: Event<MouseData>| {
                            let a2 = a.clone();
                            let action = action.clone();
                            let params = params.clone();
                            let scope = scope.clone();
                            spawn(async move {
                                let deferred = {
                                    let mut st = a2.borrow_mut();
                                    let d = dispatch_action_in(&action, &params, Some(&scope), &mut st);
                                    if let Some(v) = st.panel_view_mut() {
                                        v.layers_context_menu = None;
                                    }
                                    d
                                };
                                for eff in deferred {
                                    if let Some(od) = eff.get("open_dialog") {
                                        let dlg_id = od.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                        let raw_params = od.get("params").and_then(|p| p.as_object()).cloned().unwrap_or_default();
                                        let (live_state, outer_scope) = {
                                            let st = a2.borrow();
                                            (
                                                crate::workspace::dock_panel::build_live_state_map(&st),
                                                build_dialog_outer_scope(&st),
                                            )
                                        };
                                        super::dialog_view::open_dialog_over(
                                            &mut ctx_dialog_signal, &dlg_id, &raw_params, &live_state, &outer_scope, od.get("result_to").and_then(|r| r.as_str()));
                                    }
                                }
                                r += 1;
                            });
                        }
                    };

                    let menu_items: Vec<Element> = entries.into_iter().enumerate().map(|(i, entry)| match entry {
                        RowMenuEntry::Separator => rsx! {
                            div { key: "{i}", style: "height:1px;background-color:var(--jas-border,#555);margin:2px 0;" }
                        },
                        RowMenuEntry::Item { label, enabled: true, action, params } => {
                            let on_pick = do_action(action, params);
                            rsx! { div { key: "{i}", style: "{item_style}", "data-enabled": "true", onclick: on_pick, "{label}" } }
                        }
                        RowMenuEntry::Item { label, enabled: false, .. } => rsx! {
                            div { key: "{i}", style: "{item_style_disabled}", "data-enabled": "false", "{label}" }
                        },
                    }).collect();

                    rsx! {
                        // Backdrop to close menu on click
                        div {
                            style: "position:fixed;inset:0;z-index:9999;",
                            onclick: move |_: Event<MouseData>| {
                                let a = close_app1.clone();
                                spawn(async move {
                                    if let Some(v) = a.borrow_mut().panel_view_mut() {
                                        v.layers_context_menu = None;
                                    }
                                    close_rev1 += 1;
                                });
                            },
                            oncontextmenu: move |evt: Event<MouseData>| {
                                evt.prevent_default();
                                let a = close_app2.clone();
                                spawn(async move {
                                    if let Some(v) = a.borrow_mut().panel_view_mut() {
                                        v.layers_context_menu = None;
                                    }
                                    close_rev2 += 1;
                                });
                            },
                        }
                        // `lp_row_menu` and each item's `data-enabled` are how the
                        // web channel's layers check reads the open menu (row 266),
                        // the twin of the Mac FIFO `menu` verb's reply.
                        div {
                            id: "lp_row_menu",
                            style: "{menu_style}",
                            {menu_items.into_iter()}
                        }
                    }
                }
            }
        }
    }
}

/// Row 261 (row 257's web half): a right-click runs the row's yaml
/// `secondary_press` (layers.yaml: an unselected row becomes the sole panel
/// selection; a press inside the selection keeps it whole) on the web's
/// AppState, through the same click-behaviour runner every web click uses, in
/// the row's scope from [`layers_row_menu`]. The shell decides nothing. Returns
/// the number of declared entries, or `None` when `path` is not a row of
/// `holder` (then nothing is sent).
pub(crate) fn layers_row_secondary_press(holder: &serde_json::Value, ctx: &serde_json::Value, path: &[usize],
                                         st: &mut crate::workspace::app_state::AppState) -> Option<usize> {
    let (_, scope) = layers_row_menu(holder, ctx, path)?;
    let row = holder.get("do")?;
    let acts = resolve_click_behaviors(row, &scope, "secondary_press");
    let _deferred = run_click_behaviors(&acts, &scope, st);
    Some(acts.len())
}

/// The row menu's drawn sizes, from its CSS below: an item is 4 px padding
/// above and below an 11-px line (25 px, the box height the web layers check
/// read, run 45720004220); a separator is 1 px with 2 px margins; the menu
/// adds 2 px padding and a 1-px border top and bottom; min-width 160 px plus
/// its border.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))] // read by the wasm render (row 269)
pub(crate) const ROW_MENU_ITEM_H: f64 = 25.0;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))] // read by the wasm render (row 269)
pub(crate) const ROW_MENU_SEPARATOR_H: f64 = 5.0;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))] // read by the wasm render (row 269)
pub(crate) const ROW_MENU_CHROME_H: f64 = 6.0;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))] // read by the wasm render (row 269)
const ROW_MENU_MIN_W: f64 = 162.0;

/// The row menu's (width, height) for `entries`.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))] // read by the wasm render (row 269)
pub(crate) fn row_menu_size(entries: &[RowMenuEntry]) -> (f64, f64) {
    let h = entries.iter().map(|e| match e {
        RowMenuEntry::Separator => ROW_MENU_SEPARATOR_H,
        RowMenuEntry::Item { .. } => ROW_MENU_ITEM_H,
    }).sum::<f64>() + ROW_MENU_CHROME_H;
    (ROW_MENU_MIN_W, h)
}

/// Where a pointer-anchored menu of `w` x `h` opens in a `vw` x `vh` viewport
/// (row 269): at the pointer when it fits; flipped to the pointer's other
/// side on an axis where it does not and the other side has room; otherwise
/// clamped inside, never above or left of 0. A native menu does the same.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))] // read by the wasm render (row 269)
pub(crate) fn row_menu_origin(x: f64, y: f64, w: f64, h: f64, vw: f64, vh: f64) -> (f64, f64) {
    let axis = |p: f64, size: f64, room: f64| {
        if p + size <= room { p } else if p - size >= 0.0 { p - size } else { (room - size).max(0.0) }
    };
    (axis(x, w, vw), axis(y, h, vh))
}

/// One entry of the Layers row's yaml `context_menu:` as the web draws it
/// (STATUS-jas row 141 part 3, web half; the twin of Swift's `LayersRowMenu`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum RowMenuEntry {
    Separator,
    Item { label: String, enabled: bool, action: String, params: serde_json::Map<String, serde_json::Value> },
}

/// The `context_menu:` of `holder` (`lp_tree`) for row `path`, as the web draws
/// it: the shared resolver (`interpreter::row_menu`, which the engine's FFI also
/// exports to native shells, row 257) with each item's params resolved as a
/// behaviour's are (`resolve_behavior_params`), because the web dispatches the
/// pick itself. Returns the entries and the row's scope, or `None` when the
/// holder declares no menu or the row is not one of its rows.
pub(crate) fn layers_row_menu(holder: &serde_json::Value, ctx: &serde_json::Value, path: &[usize])
    -> Option<(Vec<RowMenuEntry>, serde_json::Value)> {
    let (shared, scope) = crate::interpreter::row_menu::row_menu(holder, ctx, path)?;
    let entries = shared.into_iter().map(|e| match e {
        crate::interpreter::row_menu::RowMenuEntry::Separator { .. } => RowMenuEntry::Separator,
        crate::interpreter::row_menu::RowMenuEntry::Item { label, enabled, action, params, .. } =>
            RowMenuEntry::Item { label, enabled, action, params: resolve_behavior_params(&params, &scope) },
    }).collect();
    Some((entries, scope))
}

/// Render a brush_preview widget: a small preview of the brush tip / stroke,
/// read from the enclosing tile's `brush` loop variable. The drawing is
/// [`crate::brush_preview::preview_svg`], the same markup the panel plan sends
/// a native shell; it paints in `currentColor`, which this view sets to the
/// theme's text colour. A brush type with no preview is an empty box.
/// Manual-floor GUI (the widget_tree gate only pins the `brush_preview` kind,
/// not the pixels).
fn render_brush_preview(el: &serde_json::Value, ctx: &Scope, _rctx: &RenderCtx) -> Element {
    // Row 318: the leaf's accessible name, on its root (a `div` needs a role,
    // or ARIA drops the name).
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    let brush = ctx.get("brush").unwrap_or(&serde_json::Value::Null);
    match crate::brush_preview::preview_svg(brush) {
        Some(inner) => {
            let svg = format!(
                r#"<svg viewBox="{}" width="100%" height="100%" preserveAspectRatio="xMidYMid meet" xmlns="http://www.w3.org/2000/svg">{inner}</svg>"#,
                crate::brush_preview::VIEWBOX
            );
            rsx! {
                div {
                    id: "{id}",
                    role: "img",
                    "aria-label": ax_name.clone(),
                    style: "width:100%;height:100%;display:flex;align-items:center;justify-content:center;pointer-events:none;color:var(--jas-text,#ccc);",
                    dangerous_inner_html: "{svg}",
                }
            }
        }
        None => rsx! { div { id: "{id}", style: "width:100%;height:100%;pointer-events:none;" } },
    }
}

/// Render an element_preview widget as a placeholder thumbnail square.
/// Row 338: `element_preview` is a decoration kind (the fixture's `decoration`
/// column): the Layers row's thumbnail sits beside the name text that names
/// the row, so the square is hidden from a screen reader and takes no name.
fn render_element_preview(el: &serde_json::Value, ctx: &Scope, _rctx: &RenderCtx) -> Element {
    let id = get_id(el);
    let sz = el.get("style").and_then(|s| s.get("size")).and_then(|v| v.as_u64()).unwrap_or(32);
    let style = build_style(el, ctx);
    rsx! {
        div {
            id: "{id}",
            "aria-hidden": decoration_hidden("element_preview"),
            "data-decoration": decoration_mark("element_preview"),
            style: "width:{sz}px;height:{sz}px;background:#fff;border-width:1px; border-style:solid; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);border-radius:1px;flex-shrink:0;{style}",
        }
    }
}

/// Row 347: a `role=button` div is a keyboard control as well as a named one.
/// It sits in the Tab order (`tabindex=0`, set beside the role), and Enter or
/// Space clicks it by its id, as the toolbar's icon buttons do. The key is the
/// button's own: its default is prevented (a focusable div that consumes no
/// key makes Chrome re-queue it; GUIEYES `gui_probe.KEY_TEXT`), and it does not
/// bubble on to the app's keydown, whose Space arm is the Hand tool's spacebar
/// pass-through. GUIEYES `tree_buttons_keyboard` drives the Layers tree's four
/// users, and `dock_tabs_keyboard` the dock's panel tabs (row 358).
pub(crate) fn activate_on_enter_or_space(dom_id: String) -> impl FnMut(Event<KeyboardData>) {
    move |evt: Event<KeyboardData>| {
        let key = evt.data().key();
        let is_space = matches!(&key, dioxus::prelude::Key::Character(c) if c == " ");
        if key != dioxus::prelude::Key::Enter && !is_space {
            return;
        }
        evt.prevent_default();
        evt.stop_propagation();
        #[cfg(target_arch = "wasm32")]
        {
            use wasm_bindgen::JsCast;
            if let Some(node) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.get_element_by_id(&dom_id))
                .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
            {
                node.click();
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = &dom_id;
    }
}

/// Render the layers panel's type filter dropdown. For other dropdowns
/// (none exist yet), falls through to placeholder.
fn render_layers_filter_dropdown(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the leaf's accessible name; row 344 puts it on the opener (a
    // `div` needs a role, or ARIA drops the name).
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    if id != "lp_filter_button" {
        return render_placeholder(el, ctx, rctx);
    }

    let style = build_style(el, ctx);
    let icon_svg = {
        let ws = super::workspace::Workspace::load();
        ws.and_then(|ws| {
            ws.icons().get("filter").map(|def| {
                let viewbox = def.get("viewbox").and_then(|v| v.as_str()).unwrap_or("0 0 16 16");
                let inner = def.get("svg").and_then(|v| v.as_str()).unwrap_or("");
                format!(r#"<svg viewBox="{viewbox}" width="14" height="14" xmlns="http://www.w3.org/2000/svg">{inner}</svg>"#)
            })
        }).unwrap_or_default()
    };

    let is_open = rctx.app.borrow().layers_filter_dropdown_open;

    // DISPATCH ON THE DECLARED `type`. This collected every item carrying a
    // `label` and a `value` until 2026-07-30, which rendered the `All` ACTION as
    // a thirteenth checkbox: clicking it checked `__all__`, no element answers
    // `__all__`, and the complement of that over the menu is the whole
    // vocabulary -- so the row meaning "show me everything" blanked the tree.
    // The partition is shared with JasSwift and pinned by the `menu` block of
    // test_fixtures/view_state/layers_type_filter.json.
    use crate::algorithms::layers_filter::MenuRowKind;
    let rows = el.get("items")
        .and_then(|v| v.as_array())
        .map(|arr| crate::algorithms::layers_filter::menu_rows(arr))
        .unwrap_or_default();

    let toggle_app = rctx.app.clone();
    let mut toggle_rev = rctx.revision;
    let on_toggle_open = move |evt: Event<MouseData>| {
        evt.stop_propagation();
        let a = toggle_app.clone();
        spawn(async move {
            let mut st = a.borrow_mut();
            st.layers_filter_dropdown_open = !st.layers_filter_dropdown_open;
            toggle_rev += 1;
        });
    };

    // The CHECKED set. Empty is the default and means everything is listed,
    // so with an empty set NO type box is ticked and the "All" row carries the
    // tick instead -- the panel reads as a mode ("All" / "these types") rather
    // than eleven boxes that are all on and all meaningless.
    // EVERY ROW TAKES THE DECLARED ROUTE (`run_pick_behavior`, WIDGET_EVENTS.md
    // "Picking a dropdown item"). Until 2026-09-26 each row mutated
    // `layers_type_filter` here, and the declared behaviors never ran in this
    // app: it hosted no `list_toggle`.
    let pick_el = el.clone();
    let pick_ctx = ctx.clone();

    let checked_types: std::collections::HashSet<String> = rctx.app.borrow()
        .layers_type_filter.iter().cloned().collect();

    let close_app = rctx.app.clone();
    // Read, never written: each row copies it into its own `mut` counter.
    let close_rev = rctx.revision;

    // Row 344: the element that OPENS the menu is the control, so it carries
    // the button role, the name and the popup state; its funnel is hidden.
    // The root takes no role: a named `group` around it said the name twice
    // and left the opener an unnamed stop.
    let expanded = if is_open { "true" } else { "false" };
    // Row 347: the opener is a keyboard control too, by its own id.
    let opener_dom_id = format!("{id}_opener");
    rsx! {
        div {
            id: "{id}",
            style: "position:relative;display:inline-flex;{style}",
            div {
                id: "{opener_dom_id}",
                class: "jas-focusable",
                tabindex: "0",
                role: "button",
                "aria-label": ax_name.clone(),
                "aria-haspopup": "true",
                "aria-expanded": expanded,
                onkeydown: activate_on_enter_or_space(opener_dom_id.clone()),
                style: "width:20px;height:20px;display:flex;align-items:center;justify-content:center;cursor:pointer;color:var(--jas-text,#ccc);",
                onclick: on_toggle_open,
                div { "aria-hidden": "true", style: "width:14px;height:14px;", dangerous_inner_html: "{icon_svg}" }
            }
            if is_open {
                {
                    // Backdrop
                    let bd_app = close_app.clone();
                    let mut bd_rev = close_rev;
                    rsx! {
                        div {
                            style: "position:fixed;inset:0;z-index:9999;",
                            onclick: move |_: Event<MouseData>| {
                                let a = bd_app.clone();
                                spawn(async move {
                                    a.borrow_mut().layers_filter_dropdown_open = false;
                                    bd_rev += 1;
                                });
                            },
                        }
                        div {
                            style: "position:absolute;top:22px;right:0;background-color:var(--jas-pane-bg,#2a2a2a);border-width:1px; border-style:solid; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);border-radius:2px;padding:4px 0;min-width:140px;z-index:10000;box-shadow:0 2px 8px rgba(0,0,0,0.5);",
                            // ONE LOOP, IN DECLARATION ORDER, each row rendered
                            // as the KIND its `type` declares. The "All" row is
                            // the menu's own first item now rather than a
                            // hand-written twin of it -- which is also how the
                            // defect hid: it was rendered here AND collected
                            // into the toggle list, so the dropdown carried two
                            // "All" rows, one of which blanked the tree.
                            for row in rows.iter() {
                                {
                                    let item_app = rctx.app.clone();
                                    let mut item_rev = close_rev;
                                    let v = row.value.clone();
                                    let v_for_key = v.clone();
                                    let label = row.label.clone();
                                    match &row.kind {
                                        // AN ACTION IS NOT A TYPE. Its tick means
                                        // "already in force", not "checked": with
                                        // an empty filter All is ticked, which is
                                        // what stops CHECKED semantics reading as
                                        // twelve switched-off boxes over a full
                                        // tree.
                                        MenuRowKind::Action(_) => {
                                            let mark = if layers_filter_item_in_force(&pick_el, &v, &pick_ctx, &rctx.app.borrow()) { "☑" } else { "☐" };
                                            let (pel, pctx) = (pick_el.clone(), pick_ctx.clone());
                                            let pv = v.clone();
                                            rsx! {
                                                div {
                                                    key: "{v_for_key}",
                                                    style: "padding:3px 12px;font-size:11px;color:var(--jas-text,#ccc);cursor:pointer;display:flex;align-items:center;gap:6px;border-bottom-width:1px; border-bottom-style:solid; border-bottom-color:var(--jas-border,#555);margin-bottom:2px;",
                                                    onclick: move |evt: Event<MouseData>| {
                                                        evt.stop_propagation();
                                                        let a = item_app.clone();
                                                        let (pel, pctx, pv) = (pel.clone(), pctx.clone(), pv.clone());
                                                        spawn(async move {
                                                            let mut st = a.borrow_mut();
                                                            // The item's OWN action runs; an action the
                                                            // runner does not know changes nothing.
                                                            run_pick_behavior(&pel, &pv, false, &pctx, &mut st);
                                                            item_rev += 1;
                                                        });
                                                    },
                                                    span { "{mark}" }
                                                    span { "{label}" }
                                                }
                                            }
                                        }
                                        MenuRowKind::Toggle => {
                                            let checked = checked_types.contains(&v);
                                            let check_mark = if checked { "☑" } else { "☐" };
                                            let (pel, pctx) = (pick_el.clone(), pick_ctx.clone());
                                            rsx! {
                                                div {
                                                    key: "{v_for_key}",
                                                    style: "padding:3px 12px;font-size:11px;color:var(--jas-text,#ccc);cursor:pointer;display:flex;align-items:center;gap:6px;",
                                                    onclick: move |evt: Event<MouseData>| {
                                                        evt.stop_propagation();
                                                        // ALT-CLICK SOLOS, mirroring the
                                                        // eye button's ratified
                                                        // Option-click solo in this same
                                                        // panel. A second Alt-click on an
                                                        // already-soloed type restores
                                                        // the full tree, as un-solo does.
                                                        let alt = evt.data().modifiers().alt();
                                                        let a = item_app.clone();
                                                        let vv = v.clone();
                                                        let (pel, pctx) = (pel.clone(), pctx.clone());
                                                        spawn(async move {
                                                            let mut st = a.borrow_mut();
                                                            run_pick_behavior(&pel, &vv, alt, &pctx, &mut st);
                                                            item_rev += 1;
                                                        });
                                                    },
                                                    span { "{check_mark}" }
                                                    span { "{label}" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Strip a known filename extension and append `.pdf`. Mirrors the
/// menu_bar helper but lives here so the YAML effect handler doesn't
/// need to reach into workspace::menu_bar.
fn pdf_filename_for_tab(filename: &str) -> String {
    crate::geometry::pdf::pdf_filename_for(filename)
}

/// Tabs widget — left-rail tab list plus a content area showing the
/// active tab. Active tab is read from `bind.value` (typically
/// `dialog.<field>`); clicking a tab writes its `id` back through the
/// dialog signal. When no bind or the bound value is empty, the first
/// tab is active and the widget is read-only.
///
/// YAML:
/// ```text
/// - id: print_tabs
///   type: tabs
///   layout: left_rail            # default; only left_rail in Phase 1B
///   bind: { value: "dialog.active_tab" }
///   tabs:
///     - { id: general, label: "General",
///         content: { type: container, children: [...] } }
///     - { id: marks_and_bleed, label: "Marks and Bleed",
///         content: { type: text, content: "Available in Phase 2" } }
///     ...
/// ```
fn render_tabs(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    let id = get_id(el);
    let style = build_style(el, ctx);
    let tabs = el.get("tabs").and_then(|t| t.as_array()).cloned().unwrap_or_default();
    if tabs.is_empty() {
        return rsx! { div { id: "{id}", style: "{style}" } };
    }

    let first_id = tabs[0]
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let bind_expr = el
        .get("bind")
        .and_then(|b| b.get("value"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let active_id: String = if bind_expr.is_empty() {
        first_id.clone()
    } else {
        match expr::eval(bind_expr, ctx) {
            Value::Str(s) if !s.is_empty() => s,
            _ => first_id.clone(),
        }
    };

    let bind_field: Option<String> = match classify_bind(bind_expr) {
        BindTarget::Dialog(f) => Some(f),
        _ => None,
    };

    // Render the active tab's content. Inactive tabs aren't rendered
    // at all (matches the spec's expectation that only General is
    // populated in Phase 1B; placeholder tabs simply swap in their
    // text content node when activated).
    let active_content = tabs
        .iter()
        .find(|t| t.get("id").and_then(|v| v.as_str()) == Some(active_id.as_str()))
        .and_then(|t| t.get("content"))
        .map(|c| render_el(c, ctx, rctx))
        .unwrap_or_else(|| rsx! { div {} });

    // Snapshot the per-tab nav data once so the rsx loop doesn't
    // borrow `tabs` again.
    let nav: Vec<(String, String, bool)> = tabs
        .iter()
        .map(|t| {
            let tid = t
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let label = t
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let active = tid == active_id;
            (tid, label, active)
        })
        .collect();

    let dialog_signal = rctx.dialog_ctx.0;
    let revision = rctx.revision;

    rsx! {
        div {
            id: "{id}",
            style: "display:flex;flex-direction:row;align-items:stretch;gap:0;{style}",
            // Left rail.
            div {
                style: "display:flex;flex-direction:column;min-width:140px;border-right-width:1px; border-right-style:solid; border-right-color:var(--jas-border,#555);padding:4px 0;background-color:var(--jas-pane-bg-dark,#2a2a2a);",
                for (tid, label, active) in nav {
                    {
                        let target = tid.clone();
                        let bind_field2 = bind_field.clone();
                        let mut sig = dialog_signal;
                        let mut rev = revision;
                        // Each branch states its colour: a fragment absent from the
                        // new style is RESTORED by dioxus's style update (row 120).
                        let bg = if active { "background-color:var(--jas-pane-bg,#3a3a3a);" } else { "background-color:transparent;" };
                        let weight = if active { "font-weight:600;" } else { "font-weight:normal;" };
                        rsx! {
                            div {
                                key: "{target}",
                                style: "padding:6px 12px;cursor:pointer;font-size:12px;color:var(--jas-text,#ccc);user-select:none;{bg}{weight}",
                                onmousedown: move |evt: Event<MouseData>| {
                                    evt.stop_propagation();
                                    if let Some(field) = &bind_field2 {
                                        if let Some(mut ds) = sig() {
                                            ds.set_value(field, serde_json::json!(target.clone()));
                                            sig.set(Some(ds));
                                        }
                                        rev += 1;
                                    }
                                },
                                "{label}"
                            }
                        }
                    }
                }
            }
            // Content area.
            div {
                style: "flex:1;padding:12px;",
                {active_content}
            }
        }
    }
}

fn render_placeholder(el: &serde_json::Value, ctx: &Scope, rctx: &RenderCtx) -> Element {
    // Row 318: the leaf's accessible name, on its root (a `div` needs a role,
    // or ARIA drops the name).
    let ax_name = crate::interpreter::foreach::leaf_ax_label(el, ctx);
    let id = get_id(el);
    let summary = el.get("summary")
        .or_else(|| el.get("type"))
        .and_then(|s| s.as_str())
        .unwrap_or("?");
    // A placeholder may carry `bind.checked` (drawn as a persistent highlight:
    // the Opacity previews mark the active editing target), `bind.disabled`,
    // and declared click behaviors. All three are generic; until row 169
    // slice 3 the previews' were a web special case keyed on their ids.
    let bind = |k: &str| el.get("bind").and_then(|b| b.get(k)).and_then(|v| v.as_str())
        .map(|e| expr::eval(e, ctx).to_bool()).unwrap_or(false);
    let (checked, disabled) = (bind("checked"), bind("disabled"));
    let border = if checked { "2px solid #4a90d9" } else { "2px solid transparent" };
    let on_click = if disabled { None } else { build_click_handler(el, ctx, rctx) };
    let cursor = if on_click.is_some() { "pointer" } else { "default" };
    let dim = if disabled { "opacity:0.5;" } else { "opacity:1;" };
    rsx! {
        div {
            id: "{id}",
            role: "img",
            "aria-label": ax_name.clone(),
            style: "padding:12px;color:var(--jas-text-dim,#999);font-size:12px;text-align:center;min-height:30px;outline:{border};outline-offset:-2px;cursor:{cursor};{dim}",
            title: "{summary}",
            onclick: move |evt| if let Some(h) = &on_click { h.call(evt) },
            "[{summary}]"
        }
    }
}

/// Top-level component that renders a panel from its YAML spec.
///
/// Call this from the dock panel rendering code, passing the panel
/// spec's content element and the evaluation context.
#[component]
pub fn YamlPanelBody(content: serde_json::Value, eval_ctx: Scope) -> Element {
    render_element(&content, &eval_ctx)
}

#[cfg(test)]
mod hue_strip_tests {
    use super::{hue_bar_value, HUE_BAR_H_GRADIENT};

    /// THE PICTURE AND THE PICK ARE ONE FUNCTION (the 10-30 finding-13 read):
    /// at each of the H gradient's evenly spaced stops, the hue the pick
    /// returns there draws as that stop's colour. Before the fix the stop one
    /// sixth down was drawn yellow and picked magenta. A tolerance of 8 per
    /// channel covers the pick's 359 maximum against the picture's 360.
    #[test]
    fn the_hue_strip_picks_the_hue_it_draws() {
        let inner = HUE_BAR_H_GRADIENT.trim_start_matches("linear-gradient(to bottom, ")
            .trim_end_matches(')');
        let stops: Vec<(u8, u8, u8)> = inner.split(", ").map(|hex| {
            let d = |c: char| u8::from_str_radix(&c.to_string(), 16).unwrap() * 17;
            let c: Vec<char> = hex.trim_start_matches('#').chars().collect();
            (d(c[0]), d(c[1]), d(c[2]))
        }).collect();
        assert_eq!(stops.len(), 7, "{HUE_BAR_H_GRADIENT}");
        for (k, want) in stops.iter().enumerate() {
            let y = k as f64 / 6.0 * 180.0;
            let hue = hue_bar_value(y, 180.0, 359.0);
            let got = crate::interpreter::color_util::hsb_to_rgb(hue, 100.0, 100.0);
            let near = |a: u8, b: u8| (a as i32 - b as i32).abs() <= 8;
            assert!(near(got.0, want.0) && near(got.1, want.1) && near(got.2, want.2),
                    "stop {k} at y {y}: drawn {want:?}, picked hue {hue:.1} = {got:?}");
        }
    }
}


/// Row 78: the Layers reveal, run only when the canvas selection CHANGED
/// since it last ran in the shown document (`TabPanelView::layers_reveal_seen`). The law is actions.yaml
/// `scroll_to_selected`'s: every strict ancestor of a selected path opens, a
/// selected container itself stays collapsed. Re-running it on every render
/// reopened a group the user had just collapsed. Swift runs the same law from
/// its Model's document setter; moving this call out of the render is row 78
/// step 3.
pub(crate) fn reveal_layers_selection_if_changed(st: &mut crate::workspace::app_state::AppState, selected_paths: &[Vec<usize>]) {
    let Some(v) = st.panel_view_mut() else { return; };
    if v.layers_reveal_seen.as_deref() == Some(selected_paths) {
        return;
    }
    for p in selected_paths {
        for i in 1..p.len() {
            v.layers_collapsed.remove(&p[..i].to_vec());
        }
    }
    v.layers_reveal_seen = Some(selected_paths.to_vec());
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::element::{Color, Fill, Stroke};
    use crate::workspace::app_state::AppState;

    /// Row 302 slice 2 (ruling 1054 condition 1, the web's generic renderer):
    /// a templated id becomes what the engine's plan carries. One that reads
    /// only the row's own variable resolves; any other is WITHHELD (no DOM
    /// id), and its template is named beside the element as data, never as
    /// an id. A static id is carried as is.
    #[test]
    fn a_dom_id_resolves_from_the_row_or_is_withheld_and_named() {
        use crate::interpreter::foreach::ROW_AS;
        let ctx = serde_json::json!({"it": {"k": "a"}, "g": {"k": "G"}, ROW_AS: "it"});
        let id = |raw: &str| dom_id(&serde_json::json!({"type": "container", "id": raw}), &ctx);
        assert_eq!(id("x_{{it.k}}"), ("x_a".to_string(), None), "the row's own variable resolves");
        assert_eq!(id("y_{{g.k}}_{{it.k}}"), (String::new(), Some("y_{{g.k}}_{{it.k}}".to_string())),
                   "an outer loop's variable is withheld, and the template named");
        assert_eq!(id("z"), ("z".to_string(), None), "a static id is carried as is");
        assert_eq!(dom_id(&serde_json::json!({"type": "text"}), &ctx), (String::new(), None), "no id, nothing named");
    }

    /// Row 302 slice 2: the web's own foreach expansion records the row's
    /// variable, as the engine's `row_scopes` does, so the renderer resolves
    /// in the same scope the plan resolves in.
    #[test]
    fn a_web_repeat_row_records_its_own_variable() {
        use crate::interpreter::foreach::{row_id, ROW_AS};
        let base: serde_json::Map<String, serde_json::Value> =
            serde_json::from_value(serde_json::json!({"keep": 1, ROW_AS: "outer"})).unwrap();
        let row = repeat_row_ctx(&base, "brush", &serde_json::json!({"slug": "s"}), 2);
        assert_eq!(row[ROW_AS], "brush", "innermost wins");
        assert_eq!(row["brush"], serde_json::json!({"slug": "s", "_index": 2}));
        assert_eq!(row["keep"], 1, "the outer scope is kept");
        assert_eq!(row_id("t_{{brush.slug}}_{{brush._index}}", &row).as_deref(), Some("t_s_2"));
    }

    /// Row 316 (309d) step 2: a container with a summary is a NAMED GROUP on
    /// the web (`role="group"` + `aria-label`), the twin of the Windows hit
    /// surface's Group peer and its Name (row 309b). The label is
    /// `foreach::ax_label`'s; the role travels with it because ARIA prohibits
    /// a name on a generic `div`. A container with no label carries neither,
    /// so its DOM is unchanged. The rows are the brush tile and the Artboards
    /// row as a web foreach expands them.
    #[test]
    fn a_container_with_a_summary_is_a_named_group() {
        use crate::interpreter::foreach::ROW_AS;
        let tile = serde_json::json!({"type": "container", "summary": "{{brush.name}}"});
        let brush = serde_json::json!({"brush": {"name": "3 pt. Round"}, "lib": {"id": "basic"}, ROW_AS: "brush"});
        assert_eq!(container_ax(&tile, &brush), (Some("group"), Some("3 pt. Round".to_string())),
                   "the brush tile, resolved by the row rule");
        let row = serde_json::json!({"type": "container", "layout": "row", "summary": "{{ab.name}}"});
        let ab = serde_json::json!({"ab": {"name": "Artboard 1"}, ROW_AS: "ab"});
        assert_eq!(container_ax(&row, &ab), (Some("group"), Some("Artboard 1".to_string())), "the Artboards row");
        let lit = serde_json::json!({"type": "container", "summary": "Brush libraries"});
        assert_eq!(container_ax(&lit, &ab), (Some("group"), Some("Brush libraries".to_string())), "a literal");
        let outer = serde_json::json!({"type": "container", "summary": "{{lib.id}}"});
        assert_eq!(container_ax(&outer, &brush), (None, None), "an outer loop's variable: no label, no role");
        let plain = serde_json::json!({"type": "container", "layout": "row"});
        assert_eq!(container_ax(&plain, &ab), (None, None), "no summary: the DOM is unchanged");
        // A SCROLLING container is not named, in every port: on the Mac a label
        // on one hides its whole subtree from the accessibility tree (measured
        // on a slot 11-28: "Brush libraries" read as a leaf, its library header
        // and its 9 tiles gone), and Windows names neither (no hit surface).
        for key in ["overflow_y", "overflow", "overflow_x"] {
            for v in ["auto", "scroll"] {
                let s = serde_json::json!({"type": "container", "summary": "Brush libraries", "style": {key: v}});
                assert_eq!(container_ax(&s, &ab), (None, None), "{key}: {v} scrolls, so it is not named");
            }
        }
        let clip = serde_json::json!({"type": "container", "summary": "Brush libraries", "style": {"overflow": "hidden"}});
        assert_eq!(container_ax(&clip, &ab).1.as_deref(), Some("Brush libraries"), "a clipped container does not scroll");
    }

    /// Row 316 (309d) step 3: the web's NATIVE Layers tree names each row and
    /// its select square from the SPEC's templates (`lp_tree`'s `do.summary`
    /// and `lp_select.summary`, read here from the shipped bundle), resolved
    /// against the engine's own row (`element_tree`'s shape) bound as `node`.
    /// The words live in layers.yaml: a tree whose spec carries no summary
    /// labels nothing, and a row the engine has no entry for is unlabelled.
    #[test]
    fn a_native_layers_row_and_its_square_are_named_by_the_specs_templates() {
        let ws = super::super::workspace::Workspace::load().expect("bundle loads");
        let tree = node_with_id(ws.panels(), "lp_tree").expect("lp_tree is in the bundle");
        let unnamed = serde_json::json!({"name": "", "type_label": "Rectangle", "name_or_type": "Rectangle"});
        let [row, sq] = tree_row_ax(tree, Some(&unnamed));
        assert_eq!(row, (Some("group"), Some("Rectangle".to_string())), "an unnamed element's row reads its type");
        assert_eq!(sq, (Some("group"), Some("Select Rectangle".to_string())), "its square says what a click does");
        let named = serde_json::json!({"name": "Layer 1", "type_label": "Layer", "name_or_type": "Layer 1"});
        let [row, sq] = tree_row_ax(tree, Some(&named));
        assert_eq!((row.1.as_deref(), sq.1.as_deref()), (Some("Layer 1"), Some("Select Layer 1")), "a named row");
        assert_eq!(tree_row_ax(tree, None), [(None, None), (None, None)], "no engine row, no label");
        let bare = serde_json::json!({"type": "tree_view",
            "do": {"type": "container", "children": [{"id": "lp_select", "type": "container"}]}});
        assert_eq!(tree_row_ax(&bare, Some(&named)), [(None, None), (None, None)], "no summary in the spec, no label");
    }

    /// Row 338: the web's NATIVE Layers tree hides each row's thumbnail as
    /// its SPEC node says. `lp_preview` is an `element_preview`, a decoration
    /// kind (the fixture's `decoration` column), so the thumbnail div carries
    /// `aria-hidden`: the row's name text beside it names the row. The answer
    /// is read from the spec, as row 316 reads the row's words, never written
    /// into the tree: a tree whose `lp_preview` is of a kind that takes a name,
    /// or that has no `lp_preview`, hides nothing.
    #[test]
    fn a_native_layers_thumbnail_is_hidden_as_its_spec_node_says() {
        let ws = super::super::workspace::Workspace::load().expect("bundle loads");
        let tree = node_with_id(ws.panels(), "lp_tree").expect("lp_tree is in the bundle");
        assert_eq!(tree_preview_hidden(tree), Some("true"), "lp_preview is an element_preview, a decoration kind");
        let named = serde_json::json!({"type": "tree_view",
            "do": {"type": "container", "children": [{"id": "lp_preview", "type": "brush_preview"}]}});
        assert_eq!(tree_preview_hidden(&named), None, "a thumbnail of a kind that takes a name is not hidden");
        let none = serde_json::json!({"type": "tree_view", "do": {"type": "container", "children": []}});
        assert_eq!(tree_preview_hidden(&none), None, "no lp_preview in the spec, nothing hidden");
        // The thumbnail div is the one that asks. The marker is built in two
        // halves so this test's own text is not a second copy of it.
        let src = include_str!("renderer.rs");
        let marker = concat!("// Preview thumbnail", " — fitted SVG of the element.");
        assert_eq!(src.matches(marker).count(), 1, "the thumbnail block, once");
        let block = src.split(marker).nth(1).expect("the thumbnail block")
            .split(concat!("// Name", " — inline input")).next().expect("its end");
        assert!(block.contains(concat!("\"aria-hidden\"", ": preview_hidden")),
                "the native thumbnail div carries the spec's answer");
    }

    /// Row 343: the web's NATIVE Layers tree names each row's eye, lock and
    /// twirl from the SPEC's nodes (`lp_eye`, `lp_lock`, `lp_twirl`, each an
    /// `icon_button`), by the leaf rule over the engine's row, as row 316 names
    /// the row and its square. The census (row 334) read them as clickable divs
    /// with no role and no name, their icons unnamed images. A tree whose spec
    /// lacks a node names nothing, and a row the engine has no entry for is
    /// unnamed. The markup: each of the three carries the role and the name the
    /// spec gave, and hides its icon.
    #[test]
    fn a_native_layers_rows_eye_lock_and_twirl_are_named_by_the_spec() {
        let ws = super::super::workspace::Workspace::load().expect("bundle loads");
        let tree = node_with_id(ws.panels(), "lp_tree").expect("lp_tree is in the bundle");
        let row = serde_json::json!({"name": "Layer 1", "type_label": "Layer", "name_or_type": "Layer 1",
                                     "visibility": "preview", "locked": false, "is_container": true});
        let want: Vec<Option<String>> = ["lp_eye", "lp_lock", "lp_twirl"].iter()
            .map(|id| node_with_id(tree, id).and_then(|n| n.get("summary")).and_then(|v| v.as_str()).map(String::from))
            .collect();
        assert!(want.iter().all(|w| w.as_deref().is_some_and(|s| !s.is_empty())), "the spec names all three ({want:?})");
        assert_eq!(tree_row_buttons_ax(tree, Some(&row)).to_vec(), want, "each is named by its spec node's summary");
        assert_eq!(tree_row_buttons_ax(tree, None), [None, None, None], "no engine row, no names");
        let bare = serde_json::json!({"type": "tree_view", "do": {"type": "container", "children": []}});
        assert_eq!(tree_row_buttons_ax(&bare, Some(&row)), [None, None, None], "no spec node, no name");
        // The markup, read from the row's own rsx (marker halves keep this
        // test's text from being a second copy).
        let src = include_str!("renderer.rs");
        for (start, end, var) in [(concat!("// Eye", " button"), concat!("// Lock", " button"), "eye"),
                                  (concat!("// Lock", " button"), concat!("// Twirl", " or gap"), "lock"),
                                  (concat!("// Twirl", " or gap"), concat!("// Preview", " thumbnail"), "twirl")] {
            assert_eq!(src.matches(start).count(), 1, "{var}: its block, once");
            let block = src.split(start).nth(1).and_then(|b| b.split(end).next()).expect("the block");
            for want in [format!("role: {var}_role"), format!("\"aria-label\": {var}_name"), format!("\"aria-hidden\": {var}_role.map(|_| \"true\")")] {
                assert!(block.contains(&want), "{var}: the block carries `{want}`");
            }
        }
    }

    /// Row 189: a `spacer` that declares `style.width` is exactly that wide and
    /// does not grow; only a spacer with no width is flexible. The width may be
    /// a template (the Layers indent, `{{node.depth * 16}}`). JasSwift's
    /// `YamlSpacerWidthRenderTest` pins the same law by pixels; the planner
    /// already states it (`panel_layout`: a spacer with a width "must not grow").
    #[test]
    fn a_spacer_with_a_width_is_fixed_and_one_without_grows() {
        let ctx = serde_json::json!({"node": {"depth": 2}});
        let lit = serde_json::json!({"type": "spacer", "style": {"width": 16}});
        let tmpl = serde_json::json!({"type": "spacer", "style": {"width": "{{node.depth * 16}}"}});
        let bare = serde_json::json!({"type": "spacer"});
        assert_eq!(spacer_style(&lit, &ctx), "width:16px;flex:0 0 16px;");
        assert_eq!(spacer_style(&tmpl, &ctx), "width:32px;flex:0 0 32px;");
        assert_eq!(spacer_style(&bare, &ctx), "flex:1;");
    }

    #[test]
    fn the_layers_row_menu_opens_inside_the_viewport() {
        // Row 269, found by the web layers check (#1113, run 45720004220): the
        // row menu opened at the pointer with no viewport clamp, so on a row
        // near the bottom of the dock its Duplicate item sat at y 914 of a
        // 900-px viewport, where no click could reach it.
        let item = || RowMenuEntry::Item { label: "x".into(), enabled: true, action: "a".into(),
                                           params: serde_json::Map::new() };
        let entries = vec![item(), item(), item(), RowMenuEntry::Separator, item(), RowMenuEntry::Separator,
                           item(), item()];
        let (w, h) = row_menu_size(&entries);
        assert_eq!(h, 6.0 * ROW_MENU_ITEM_H + 2.0 * ROW_MENU_SEPARATOR_H + ROW_MENU_CHROME_H);
        assert!(w >= 160.0, "the CSS min-width");
        // Fits: it opens at the pointer.
        assert_eq!(row_menu_origin(100.0, 100.0, w, h, 1440.0, 900.0), (100.0, 100.0));
        // The measured case: no room below, room above: it flips above the pointer.
        let (_, y) = row_menu_origin(1273.0, 887.0, w, h, 1440.0, 900.0);
        assert_eq!(y, 887.0 - h, "flips above the pointer");
        assert!(y + h <= 900.0 && y >= 0.0);
        // No room right: it flips left of the pointer.
        let (x, _) = row_menu_origin(1400.0, 100.0, w, h, 1440.0, 900.0);
        assert_eq!(x, 1400.0 - w);
        // Room on neither side: clamped inside, never negative.
        assert_eq!(row_menu_origin(50.0, 60.0, w, h, 120.0, 100.0), (0.0, 0.0));
        let (x, y) = row_menu_origin(10.0, 90.0, w, h, 400.0, 120.0);
        assert!(y >= 0.0 && y + h <= 120.0_f64.max(h) && x == 10.0, "({x}, {y})");
    }

    #[test]
    fn a_combo_whose_bind_is_computed_still_runs_its_declared_change() {
        // Row 268: the Gradient Location combo's bind became an `if … then …`
        // expression (row 198), which names no panel field, so the web's
        // onchange took `BindTarget::None => {}` and dropped the declared
        // `change` behavior with it: gradient.stop_location failed on every
        // web level-2 run from 11-21 08:55Z. The behavior must run with
        // `event.value` the committed value.
        let el = serde_json::json!({
            "type": "combo_box",
            "bind": { "value": "if panel.selected_midpoint_index >= 0 then 1 else 0" },
            "behavior": [{ "event": "change",
                           "effects": [{ "set": { "gradient_stop_picking": "event.value" } }] }]
        });
        assert!(matches!(classify_bind(el["bind"]["value"].as_str().unwrap()), BindTarget::None),
                "the precondition: a computed bind names no field");
        let mut st = crate::workspace::app_state::AppState::new();
        assert!(!st.gradient_panel.picking, "positive control: the key starts false");
        let ctx = serde_json::json!({ "panel": { "selected_midpoint_index": -1 } });
        commit_computed_bind(&el, "true", &ctx, &mut st);
        assert!(st.gradient_panel.picking, "the declared change behavior ran with event.value");
        // A computed bind with NO declared behavior is a no-op, never a panic.
        let bare = serde_json::json!({ "type": "combo_box", "bind": { "value": "1 + 1" } });
        commit_computed_bind(&bare, "5", &ctx, &mut st);
    }

    /// Row 270: a dialog select's declared `change` behavior, its action's
    /// effects included, as the web must run it. Read from the SHIPPED
    /// Artboard Options widgets, so a YAML change cannot drift past this.
    #[test]
    fn a_dialog_selects_change_writes_its_dialog_fields() {
        fn find<'a>(n: &'a serde_json::Value, id: &str) -> Option<&'a serde_json::Value> {
            match n {
                serde_json::Value::Object(m) => {
                    if m.get("id").and_then(|v| v.as_str()) == Some(id) { return Some(n); }
                    m.values().find_map(|v| find(v, id))
                }
                serde_json::Value::Array(a) => a.iter().find_map(|v| find(v, id)),
                _ => None,
            }
        }
        let ws = crate::interpreter::workspace::Workspace::load().expect("bundle");
        let dlg = &ws.dialogs()["artboard_options"];
        let fill = find(dlg, "ao_fill_dropdown").expect("the fill select");
        let preset = find(dlg, "ao_preset").expect("the preset select");
        let dialog = serde_json::json!({ "fill": "transparent", "width": 100.0, "height": 100.0 });
        let dialog = dialog.as_object().unwrap();
        let params = serde_json::Map::new();
        let (w, rest) = dialog_behavior_effects(fill, &serde_json::json!("white"), dialog, &params);
        assert_eq!(w, vec![("fill".to_string(), serde_json::json!("#ffffff"))], "White writes dialog.fill");
        assert!(rest.is_empty(), "{rest:?}");
        let (w, _) = dialog_behavior_effects(fill, &serde_json::json!("transparent"), dialog, &params);
        assert_eq!(w, vec![("fill".to_string(), serde_json::json!("transparent"))]);
        let (w, rest) = dialog_behavior_effects(fill, &serde_json::json!("custom"), dialog, &params);
        assert!(w.is_empty(), "Custom writes no field itself: {w:?}");
        assert!(rest.iter().any(|(e, _)| e.get("dispatch").is_some()), "Custom opens the picker: {rest:?}");
        // A `dialog.preset` bind: the select's Dialog arm writes the pick into
        // the dialog FIRST, and the behavior's `preset: "dialog.preset"` reads it.
        let mut picked = dialog.clone();
        picked.insert("preset".into(), serde_json::json!("letter"));
        let (w, _) = dialog_behavior_effects(preset, &serde_json::json!("letter"), &picked, &params);
        let got: std::collections::HashMap<_, _> = w.into_iter().collect();
        assert_eq!((got.get("width").and_then(|v| v.as_f64()), got.get("height").and_then(|v| v.as_f64())),
                   (Some(612.0), Some(792.0)), "Letter is 612 x 792, the option's own label");
    }

    /// Row 117: the web's Layers tree is `render_tree_view`, never the generic
    /// foreach expansion, although `lp_tree` carries `foreach` + `do` for the
    /// plan. Read from the shipped workspace, so a re-typed widget reds this.
    #[test]
    fn a_tree_view_with_a_foreach_is_the_native_tree_on_the_web() {
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace");
        fn find<'a>(n: &'a serde_json::Value, id: &str) -> Option<&'a serde_json::Value> {
            if n.get("id").and_then(|v| v.as_str()) == Some(id) { return Some(n); }
            for k in ["children", "content", "do"] {
                if let Some(c) = n.get(k) {
                    if let Some(a) = c.as_array() {
                        if let Some(f) = a.iter().find_map(|x| find(x, id)) { return Some(f); }
                    } else if let Some(f) = find(c, id) { return Some(f); }
                }
            }
            None
        }
        let tree = find(ws.panel("layers_panel_content").expect("layers"), "lp_tree").expect("lp_tree");
        assert!(tree.get("foreach").is_some() && tree.get("do").is_some(),
                "the fixture must carry the shape that took the wrong branch: {tree}");
        assert!(!expands_as_foreach(tree), "lp_tree must reach render_tree_view");
        // The control: an ordinary foreach still expands.
        let list = serde_json::json!({"type": "container", "foreach": {"source": "x", "as": "i"}, "do": {"type": "text"}});
        assert!(expands_as_foreach(&list));
        assert!(!expands_as_foreach(&serde_json::json!({"type": "container"})), "no foreach, no expansion");
    }

    /// Row 111 (web): the dock scrolls by the SMALLEST amount, and not at all
    /// when the group is already in view. Coordinates are one space; the view
    /// is [100, 500].
    #[test]
    fn nearest_scroll_delta_is_the_smallest_scroll() {
        assert_eq!(nearest_scroll_delta(200.0, 240.0, 100.0, 500.0), 0.0, "inside: no scroll");
        assert_eq!(nearest_scroll_delta(100.0, 500.0, 100.0, 500.0), 0.0, "exactly the view: no scroll");
        assert_eq!(nearest_scroll_delta(560.0, 600.0, 100.0, 500.0), 100.0, "below: bring its bottom to the view's");
        assert_eq!(nearest_scroll_delta(40.0, 80.0, 100.0, 500.0), -60.0, "above: bring its top to the view's");
        assert_eq!(nearest_scroll_delta(480.0, 520.0, 100.0, 500.0), 20.0, "half below: the 20 px it overhangs");
        assert_eq!(nearest_scroll_delta(600.0, 1100.0, 100.0, 500.0), 500.0, "taller than the view: align its top");
        assert_eq!(nearest_scroll_delta(40.0, 600.0, 100.0, 500.0), -60.0, "taller and above: align its top");
    }

    /// The web's value loops honour a behavior's `condition`. Driven on the
    /// SHIPPED orientation group: in a portrait dialog, committing "portrait"
    /// must not run `toggle_artboard_orientation`, while "landscape" must.
    #[test]
    fn a_value_loop_honours_the_shipped_orientation_condition() {
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace loads");
        fn find<'a>(n: &'a serde_json::Value, id: &str) -> Option<&'a serde_json::Value> {
            if n.get("id").and_then(|v| v.as_str()) == Some(id) { return Some(n); }
            match n {
                serde_json::Value::Object(m) => m.values().find_map(|v| find(v, id)),
                serde_json::Value::Array(a) => a.iter().find_map(|v| find(v, id)),
                _ => None,
            }
        }
        let group = find(ws.dialog("artboard_options").expect("dialog"), "ao_orientation").expect("ao_orientation");
        let b = &group["behavior"][0];
        assert!(b.get("condition").is_some(), "the control: the shipped behavior is guarded");
        let ctx = |v: &str| serde_json::json!({"dialog": {"width": 100, "height": 200}, "event": {"value": v}});
        assert!(!behavior_condition_holds(b, &ctx("portrait")), "the shown orientation does not toggle");
        assert!(behavior_condition_holds(b, &ctx("landscape")), "the other orientation toggles");
        assert!(behavior_condition_holds(&serde_json::json!({"action": "x"}), &ctx("portrait")),
                "no condition: the behavior runs");
    }

    /// THE LAYERS-PANEL ROW LABEL, pinned as a VALUE in both ports.
    ///
    /// This side was already generic over `common().name`; JasSwift's
    /// `elementDisplayName` pattern-matched `.layer` alone, so a named Rect
    /// showed `<Rectangle>` there and "hull" here. The widget-tree panel
    /// goldens could not see it — MEASURED: flipping the Swift function moved
    /// zero golden bytes, because no golden carries a named non-layer element.
    /// Twin: `JasSwift/Tests/Panels/LayersRowLabelTests.swift`, which also
    /// pins the twelve `<Type>` strings against this function's `tree_type_label`.
    #[test]
    fn tree_row_label_prefers_the_name_over_the_bracketed_type() {
        use crate::geometry::element::{CommonProps, Element, RectElem};
        use crate::geometry::live::{CompoundOperation, CompoundShape, LiveVariant};

        fn rect(name: Option<&str>) -> Element {
            Element::Rect(RectElem {
                x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
                fill: None, stroke: None,
                common: CommonProps {
                    name: name.map(|s| s.to_string()),
                    ..CommonProps::default()
                },
                fill_gradient: None, stroke_gradient: None,
            })
        }
        fn compound(name: Option<&str>) -> Element {
            Element::Live(LiveVariant::CompoundShape(CompoundShape {
                operation: CompoundOperation::Union,
                operands: vec![], fill: None, stroke: None,
                common: CommonProps {
                    name: name.map(|s| s.to_string()),
                    ..CommonProps::default()
                },
            }))
        }

        assert_eq!(tree_elem_display_name(&rect(Some("hull"))), ("hull".into(), true));
        assert_eq!(tree_elem_display_name(&compound(Some("prow"))), ("prow".into(), true));
        // The fallback half, so the rule cannot become "always the name".
        assert_eq!(tree_elem_display_name(&rect(None)), ("<Rectangle>".into(), false));
        assert_eq!(
            tree_elem_display_name(&compound(None)),
            ("<Compound Shape>".into(), false)
        );
        // An EMPTY name is not a name.
        assert_eq!(tree_elem_display_name(&rect(Some(""))), ("<Rectangle>".into(), false));
    }

    fn make_state_with_colors(fill_hex: &str, stroke_hex: &str) -> AppState {
        let mut st = AppState::new();
        st.app_default_fill = Color::from_hex(fill_hex).map(Fill::new);
        st.app_default_stroke = Color::from_hex(stroke_hex).map(|c| Stroke::new(c, 1.0));
        st
    }

    /// A number_input's commit is clamped to its DECLARED bounds, on the dialog
    /// path as well as the panel path.
    ///
    /// This was the widget half of risk R9 (transcripts/CORPUS_CENSUS.md §7).
    /// The panel branch clamped and the dialog branch did not, so typing 150
    /// into the Color Picker's `c` field — which declares `max: 100` — committed
    /// 100 in JasSwift (whose `renderNumberInput` clamps on commit) and 150
    /// here, and the 150 then reached `cmyk()`. An UNDECLARED bound must stay
    /// unclamped: Tracking is signed and declares neither.
    #[test]
    fn declared_bounds_clamp_a_number_commit() {
        assert_eq!(clamp_to_declared(150.0, Some(0.0), Some(100.0)), 100.0);
        assert_eq!(clamp_to_declared(-5.0, Some(0.0), Some(100.0)), 0.0);
        assert_eq!(clamp_to_declared(42.0, Some(0.0), Some(100.0)), 42.0);
        assert_eq!(clamp_to_declared(-50.0, None, None), -50.0);
        assert_eq!(clamp_to_declared(1e9, Some(1.0), None), 1e9);
        assert_eq!(clamp_to_declared(0.0, Some(1.0), None), 1.0);
    }

    /// ANCESTORS ARE CARRIED, NEVER MATCHED.
    ///
    /// JYH's ruling, council 2026-07-30. A row present only because a
    /// descendant needs it is scaffolding, and scaffolding must not answer a
    /// search: otherwise a group named "sunset" satisfies a search for "sun"
    /// while the type filter says containers are not content, and an artist who
    /// asked for circles named sun sees a group row and no circles.
    ///
    /// The predicate is `!ancestor_only && label contains query`, and this pins
    /// the first half -- the half that is easy to drop, because without it
    /// every test still passes on documents whose containers happen not to
    /// match.
    #[test]
    fn a_carried_ancestor_cannot_satisfy_a_search() {
        // Two rows: a group named "sunset" carried by the type filter, and a
        // circle named "moon" that is content.
        let carried = |name: &str, anc: bool| (name.to_string(), anc);
        let rows = vec![carried("sunset", true), carried("moon", false)];
        let q = "sun";

        let matched: Vec<&str> = rows.iter()
            .filter(|(n, anc)| !anc && n.to_lowercase().contains(q))
            .map(|(n, _)| n.as_str())
            .collect();
        assert!(matched.is_empty(),
                "the carried group must not match, though its label contains the query");

        // With the guard dropped -- the shape this test exists to forbid.
        let naive: Vec<&str> = rows.iter()
            .filter(|(n, _)| n.to_lowercase().contains(q))
            .map(|(n, _)| n.as_str())
            .collect();
        assert_eq!(naive, vec!["sunset"],
                   "without the ancestor guard the scaffolding answers instead");
    }

    /// A PREFIXED ATTRIBUTE OBLIGES THE ROOT SVG TO DECLARE ITS PREFIX.
    ///
    /// `element_svg` emits `inkscape:label` for any element that has a name.
    /// The Layers row thumbnail wraps that output in a minimal `<svg>` which
    /// declared only the default namespace, so every named element produced XML
    /// with an undeclared prefix -- invalid, and rejected outright by a strict
    /// parser rather than degraded.
    ///
    /// It stayed invisible because thumbnails only carry a label once elements
    /// HAVE names, and naming every element only became easy in both ports on
    /// 2026-07-30. JYH renamed three things and the console filled with
    /// namespace errors.
    ///
    /// The codebase had already learned this exact lesson for the `jas:`
    /// prefix -- `CrossLanguageTests` asserts that a `jas:`-prefixed attribute
    /// obliges `xmlns:jas`, and records that an undeclared prefix "makes the
    /// strict parser reject the whole file". The lesson was pinned for one
    /// prefix and not for the class.
    /// The thumbnail's viewBox is in the units its content is written in:
    /// `element_svg` writes px (pt x 96/72), so an unscaled viewBox is a third
    /// too small and the thumbnail shows its upper-left corner. Twin of the
    /// Mac's `LayersThumbnailBoxTests` (the Mac had exactly that defect).
    /// Both sides are read from the emitted SVG.
    #[test]
    fn a_rect_sits_inside_its_thumbnails_view_box() {
        use crate::geometry::element::{CommonProps, Element, RectElem};
        let rect = Element::Rect(RectElem {
            x: 10.0, y: 10.0, width: 30.0, height: 30.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: None, common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        });
        let svg = tree_preview_svg(&rect);
        let attr = |tag: &str, name: &str| -> f64 {
            let at = svg.find(tag).unwrap_or_else(|| panic!("no {tag} in {svg}"));
            let key = format!(" {name}=\"");
            let i = svg[at..].find(&key).unwrap_or_else(|| panic!("no {name} on {tag}: {svg}")) + at + key.len();
            let j = svg[i..].find('"').unwrap() + i;
            svg[i..j].parse().unwrap_or_else(|_| panic!("{name} is not a number: {svg}"))
        };
        let vb: Vec<f64> = {
            let i = svg.find("viewBox=\"").expect("a viewBox") + "viewBox=\"".len();
            let j = svg[i..].find('"').unwrap() + i;
            svg[i..j].split(' ').map(|n| n.parse().expect("a number")).collect()
        };
        assert_eq!(vb.len(), 4, "{svg}");
        let (x, y, w, h) = (attr("<rect", "x"), attr("<rect", "y"), attr("<rect", "width"), attr("<rect", "height"));
        assert!(x >= vb[0] && y >= vb[1], "content starts inside the box: {svg}");
        assert!(x + w <= vb[0] + vb[2] + 1e-9 && y + h <= vb[1] + vb[3] + 1e-9, "content ends inside the box: {svg}");
    }

    #[test]
    fn a_named_elements_thumbnail_declares_every_prefix_it_uses() {
        use crate::geometry::element::{CommonProps, Element, RectElem};
        let named = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: None,
            common: CommonProps { name: Some("Hello".into()), ..CommonProps::default() },
            fill_gradient: None, stroke_gradient: None,
        });
        let svg = tree_preview_svg(&named);
        assert!(svg.contains("inkscape:label"),
                "fixture must actually exercise the prefix, or it proves nothing");
        assert!(svg.contains("xmlns:inkscape="),
                "an inkscape:-prefixed attribute obliges the root <svg> to \
                 declare xmlns:inkscape; emitted: {svg}");

        // EVERY prefix, not just the one that bit us. If a serializer starts
        // emitting `sodipodi:` or `jas:` into a thumbnail, this fails rather
        // than shipping invalid XML for a second time.
        for prefix in ["inkscape", "sodipodi", "jas"] {
            if svg.contains(&format!("{prefix}:")) && !svg.contains(&format!("xmlns:{prefix}=")) {
                panic!("thumbnail uses the `{prefix}:` prefix without declaring \
                        xmlns:{prefix}; emitted: {svg}");
            }
        }
    }

    /// The CLASS, not the instance: a gradient fill writes `jas:fill-gradient`,
    /// so the thumbnail must declare `xmlns:jas` too. Twin of the Mac's
    /// `everyPrefixAThumbnailUsesIsDeclared`; both prefix sets are read from
    /// the emitted bytes.
    #[test]
    fn a_gradient_thumbnail_declares_the_jas_prefix() {
        use crate::geometry::element::{Color, CommonProps, Element, Gradient, RectElem};
        let g = Gradient::seed(Some(Color::rgb(1.0, 0.0, 0.0)));
        let graded = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: None, common: CommonProps::default(),
            fill_gradient: Some(Box::new(g)), stroke_gradient: None,
        });
        let svg = tree_preview_svg(&graded);
        assert!(svg.contains(" jas:"), "the case must exercise the jas: prefix: {svg}");
        assert!(svg.contains("xmlns:jas="), "a jas:-prefixed attribute obliges xmlns:jas: {svg}");
    }

    /// A SELF-REFERENTIAL PARAM MUST RESOLVE TO THE NEW VALUE.
    ///
    /// `layers.yaml` declares the search input's behavior as
    /// `{ event: input, action: set_layers_search,
    ///    params: { query: "panel.search_query" } }` -- the parameter names the
    /// very field being edited. Evaluated against the raw render context that
    /// yields the PREVIOUS keystroke, so the tree would filter one character
    /// behind forever, and no test that dispatched `set_layers_search` directly
    /// would ever see it: the bug lives entirely in which context the params
    /// are resolved against.
    ///
    /// So this pins the two halves together -- the patch, and the resolution --
    /// rather than either alone.
    #[test]
    fn a_self_referential_param_resolves_to_the_committed_value() {
        let ctx = serde_json::json!({ "panel": { "search_query": "ol" } });
        let decl: serde_json::Map<String, serde_json::Value> =
            serde_json::from_value(serde_json::json!({ "query": "panel.search_query" }))
                .unwrap();

        // Against the RAW context: the stale value. This is the defect.
        let stale = resolve_behavior_params(&decl, &ctx);
        assert_eq!(stale.get("query").and_then(|v| v.as_str()), Some("ol"));

        // Against the PATCHED context: the keystroke just typed.
        let patched = patch_ctx_for_input(
            &ctx, "search_query", &serde_json::Value::String("old".into()));
        let fresh = resolve_behavior_params(&decl, &patched);
        assert_eq!(fresh.get("query").and_then(|v| v.as_str()), Some("old"),
                   "the declared param must see the value being committed, not \
                    the one it is replacing");

        // `event.value` is published too, the other spelling a behavior may use.
        assert_eq!(patched.pointer("/event/value").and_then(|v| v.as_str()),
                   Some("old"));
        // And the patch must not disturb anything else in scope.
        let ctx2 = serde_json::json!({
            "panel": { "search_query": "a", "other": 1 }, "global": { "z": true }
        });
        let p2 = patch_ctx_for_input(
            &ctx2, "search_query", &serde_json::Value::String("b".into()));
        assert_eq!(p2.pointer("/panel/other").and_then(|v| v.as_i64()), Some(1));
        assert_eq!(p2.pointer("/global/z").and_then(|v| v.as_bool()), Some(true));
    }

    /// THE LAYERS TYPE FILTER READS THE ELEMENT, NOT ITS LABEL.
    ///
    /// `layers.yaml` (`lp_filter_button`): "Unchecking a type hides all
    /// elements of that type from the tree." ALL of that type — a rectangle
    /// the artist has named "roof" is still a rectangle.
    ///
    /// This port used to recover the type by parsing the row label, matching
    /// `<Rectangle>` apart and letting everything else fall to `""`. That was
    /// correct by construction only while Layers alone could be named; once
    /// every element could, a named element's label became its name, `""`
    /// matched nothing hidden, and NAMING AN ELEMENT EXEMPTED IT FROM THE
    /// FILTER. JasSwift's `typeValue` matched on the element throughout, so
    /// this was a one-port defect and the fix converges the two.
    ///
    /// Twin: `JasSwift/Tests/Panels/LayersTypeFilterTests.swift`.
    #[test]
    fn the_type_filter_reads_the_element_not_its_label() {
        use crate::geometry::element::{CommonProps, Element, EllipseElem, LayerElem, RectElem};
        use crate::geometry::live::{CompoundOperation, CompoundShape, LiveVariant};

        fn named(name: Option<&str>) -> CommonProps {
            CommonProps { name: name.map(String::from), ..CommonProps::default() }
        }
        fn rect(name: Option<&str>) -> Element {
            Element::Rect(RectElem {
                x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
                fill: None, stroke: None, common: named(name),
                fill_gradient: None, stroke_gradient: None,
            })
        }
        fn circle(name: Option<&str>) -> Element {
            Element::Ellipse(EllipseElem {
                cx: 0.0, cy: 0.0, rx: 5.0, ry: 5.0,
                fill: None, stroke: None, common: named(name),
                fill_gradient: None, stroke_gradient: None,
            })
        }
        fn layer(children: Vec<Element>) -> Element {
            Element::Layer(LayerElem {
                children: children.into_iter().map(std::rc::Rc::new).collect(),
                common: named(Some("Layer 1")),
                isolated_blending: false,
                knockout_group: false,
                color: None,
            })
        }

        // ── The mapping itself, including the two spellings that used to be
        //    recoverable from a label and the one that never was.
        assert_eq!(tree_type_value(&rect(None)), "rectangle");
        assert_eq!(tree_type_value(&rect(Some("roof"))), "rectangle",
                   "a name must not change an element's TYPE");
        assert_eq!(tree_type_value(&circle(Some("sun"))), "circle");
        assert_eq!(tree_type_value(&layer(vec![])), "layer");
        // Spelled to match JasSwift's `.live` arm. No menu item offers it, so
        // Live is unfilterable in BOTH ports -- a shared gap by agreement
        // rather than a divergence waiting to happen.
        assert_eq!(
            tree_type_value(&Element::Live(LiveVariant::CompoundShape(CompoundShape {
                operation: CompoundOperation::Union,
                operands: vec![], fill: None, stroke: None,
                common: named(Some("prow")),
            }))),
            "live"
        );

        // ── End to end through the flattener, which is where the defect was
        //    reachable: an UNNAMED and a NAMED rectangle beside a circle.
        let layers = vec![layer(vec![
            rect(None),
            rect(Some("roof")),
            circle(None),
        ])];
        let empty = TreeHashSet::new();
        let rows = tree_flatten_layers(&layers, &empty, &empty, &[], &None);

        let hide_rects: TreeHashSet<String> = ["rectangle".to_string()].into_iter().collect();
        let keep = tree_type_filter_keep(
            rows.iter().map(|r| (r.path.as_slice(), r.type_value)),
            &hide_rects,
        );
        let surviving: Vec<&str> = rows.iter()
            .filter(|r| keep.contains(&r.path))
            .map(|r| r.type_value)
            .collect();

        // The layer survives as an ancestor of the circle; BOTH rectangles go.
        assert_eq!(surviving, vec!["layer", "circle"],
                   "the named rectangle escaped the filter -- this is the defect");
        assert!(!rows.iter().filter(|r| keep.contains(&r.path))
                    .any(|r| r.display_name == "roof"),
                "the row labelled `roof` must be gone; it is a rectangle");

        // ── The ancestor rule, stated as its own claim: hiding the CONTAINER
        //    type does NOT remove it while a descendant survives, because a
        //    tree cannot draw a child without its parent row. Deliberate, and
        //    identical in JasSwift -- council owns whether it is what
        //    "hides all elements of that type" ought to mean.
        let hide_layers: TreeHashSet<String> = ["layer".to_string()].into_iter().collect();
        let keep = tree_type_filter_keep(
            rows.iter().map(|r| (r.path.as_slice(), r.type_value)),
            &hide_layers,
        );
        assert!(keep.contains(&vec![0]),
                "the layer is retained as an ancestor of its visible children");

        // ── An empty hidden set is not this function's business, but a set
        //    naming a type nothing has must not remove anything.
        let hide_text: TreeHashSet<String> = ["text".to_string()].into_iter().collect();
        let keep = tree_type_filter_keep(
            rows.iter().map(|r| (r.path.as_slice(), r.type_value)),
            &hide_text,
        );
        assert_eq!(keep.len(), rows.len(), "no row is a Text element");
    }

    #[test]
    fn get_app_state_field_fill_color() {
        let st = make_state_with_colors("ff0000", "0000ff");
        assert_eq!(
            get_app_state_field("fill_color", &st),
            serde_json::Value::String("#ff0000".to_string())
        );
    }

    #[test]
    fn get_app_state_field_stroke_color() {
        let st = make_state_with_colors("ff0000", "0000ff");
        assert_eq!(
            get_app_state_field("stroke_color", &st),
            serde_json::Value::String("#0000ff".to_string())
        );
    }

    // ── STROKEWIDTH: the YAML colour route is COLOUR-only ─────────
    //
    // A swatch / hex click writes state.stroke_color (or fill_color)
    // through set_app_state_field. It used to stamp
    // `Stroke::new(color, default_width)` over the selection, so a swatch
    // click reset a 5pt dashed line to a plain 1pt stroke — the same
    // clobber as the Stroke panel's, on the colour route.
    fn state_with_selected_stroked_line(stroke: Stroke) -> AppState {
        use crate::geometry::element::{CommonProps, Element, LayerElem, LineElem};
        use crate::document::document::{Document, ElementSelection};
        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(crate::workspace::app_state::TabState::new());
            st.active_tab = 0;
        }
        let line = Element::Line(LineElem {
            x1: 0.0, y1: 0.0, x2: 100.0, y2: 0.0,
            stroke: Some(stroke),
            width_points: Vec::new(),
            common: CommonProps::default(),
            stroke_gradient: None,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(line)],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps::default(),
            color: None,
        });
        st.tabs[st.active_tab].model.set_document_for_test(Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: vec![ElementSelection::all(vec![0, 0])],
            ..Document::default()
        });
        st
    }

    #[test]
    fn yaml_stroke_color_write_keeps_every_other_attribute() {
        use crate::geometry::element::{Arrowhead, LineCap};
        let mut base = Stroke::new(Color::from_hex("ff0000").unwrap(), 5.0);
        base.linecap = LineCap::Round;
        base.dash_pattern = [7.0, 3.0, 0.0, 0.0, 0.0, 0.0];
        base.dash_len = 2;
        base.end_arrow = Arrowhead::Diamond;
        base.opacity = 0.5;
        let mut st = state_with_selected_stroked_line(base);
        st.app_default_stroke = Some(Stroke::new(Color::BLACK, 1.0));
        st.tabs[st.active_tab].model.default_stroke = Some(Stroke::new(Color::BLACK, 1.0));
        set_app_state_field("stroke_color", &serde_json::json!("#0000ff"), &mut st);
        let s = st.tab().unwrap().model.document()
            .get_element(&vec![0usize, 0]).unwrap()
            .stroke().cloned().unwrap();
        assert_eq!(s.color, Color::from_hex("0000ff").unwrap());
        assert_eq!(s.width, 5.0, "5pt line must STAY 5pt");
        assert_eq!(s.linecap, LineCap::Round);
        assert_eq!(s.dash_array(), &[7.0, 3.0]);
        assert_eq!(s.end_arrow, Arrowhead::Diamond);
        assert_eq!(s.opacity, 0.5);
    }

    #[test]
    fn yaml_fill_color_write_keeps_fill_opacity() {
        use crate::geometry::element::{CommonProps, Element, LayerElem, RectElem};
        use crate::document::document::{Document, ElementSelection};
        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(crate::workspace::app_state::TabState::new());
            st.active_tab = 0;
        }
        let mut fill = Fill::new(Color::from_hex("ff0000").unwrap());
        fill.opacity = 0.25;
        let rect = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: Some(fill), stroke: None,
            common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![std::rc::Rc::new(rect)],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps::default(),
            color: None,
        });
        st.tabs[st.active_tab].model.set_document_for_test(Document {
            layers: vec![layer],
            selected_layer: 0,
            selection: vec![ElementSelection::all(vec![0, 0])],
            ..Document::default()
        });
        set_app_state_field("fill_color", &serde_json::json!("#0000ff"), &mut st);
        let f = st.tab().unwrap().model.document()
            .get_element(&vec![0usize, 0]).unwrap()
            .fill().cloned().unwrap();
        assert_eq!(f.color, Color::from_hex("0000ff").unwrap());
        assert_eq!(f.opacity, 0.25, "fill opacity must survive a colour write");
    }

    #[test]
    fn get_app_state_field_null_fill() {
        let mut st = AppState::new();
        st.app_default_fill = None;
        assert_eq!(get_app_state_field("fill_color", &st), serde_json::Value::Null);
    }

    // The flat global `stroke_width` and the panel's `weight` field are ONE
    // slot in this port, so a global write must land on the panel field the
    // apply reads — like every other `stroke_*` key. It used to move only
    // the default strokes, leaving the committed weight stale.
    // The Align panel's key-object path reaches AppState through the shared
    // path reader, in both of its routes: the global mirror key and the
    // panel key. Null clears it.
    #[test]
    fn align_key_object_path_writes_parse_the_path() {
        let mut st = make_state_with_colors("ffffff", "000000");
        if st.tabs.is_empty() {
            st.tabs.push(crate::workspace::app_state::TabState::new());
            st.active_tab = 0;
        }
        set_app_state_field("align_key_object_path",
                            &serde_json::json!({"__path__": [0, 2]}), &mut st);
        assert_eq!(st.align_key(), Some(vec![0, 2]));
        set_app_state_field("align_key_object_path", &serde_json::Value::Null, &mut st);
        assert_eq!(st.align_key(), None);

        // The panel route: a non-string value passes through unevaluated;
        // a string is an expression, and align.yaml clears with "null".
        let set = serde_json::json!({"key": "key_object_path", "value": {"__path__": [1, 3]}});
        apply_set_panel_state_with_ctx(set.as_object().unwrap(), &mut st, None);
        assert_eq!(st.align_key(), Some(vec![1, 3]));
        let clear = serde_json::json!({"key": "key_object_path", "value": "null"});
        apply_set_panel_state_with_ctx(clear.as_object().unwrap(), &mut st, None);
        assert_eq!(st.align_key(), None);
    }

    #[test]
    fn global_stroke_width_write_lands_on_the_panel_weight() {
        let mut st = make_state_with_colors("ffffff", "000000");
        set_app_state_field("stroke_width", &serde_json::json!(7.5), &mut st);
        assert_eq!(st.stroke_panel.weight, 7.5,
                   "the global weight write must reach the panel field");
        assert_eq!(st.app_default_stroke.unwrap().width, 7.5);
    }

    /// The Stroke panel's Swap button, on the web's typed slot, run as the
    /// bundle declares its click: one press trades the start arrowhead and its
    /// scale with the end's. Until 2026-10-25 the button declared four effects
    /// inline: the array-form `swap_panel_state` swapped this slot and the
    /// `swap` of the `stroke_*` state keys (which write the same slot) swapped
    /// it back, so on the web the button did nothing (measured: this arm, run
    /// over those four effects, read the seed unchanged). It now runs
    /// `swap_arrowheads`, whose `swap_panel_state` names its panel and so goes
    /// to the store, leaving one swap on this slot.
    #[test]
    fn the_stroke_swap_button_trades_start_and_end_once_on_the_typed_slot() {
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace");
        fn find<'a>(n: &'a serde_json::Value, id: &str) -> Option<&'a serde_json::Value> {
            if n.get("id").and_then(|v| v.as_str()) == Some(id) { return Some(n); }
            n.get("children")?.as_array()?.iter().find_map(|c| find(c, id))
        }
        let button = find(&ws.panel("stroke_panel_content").unwrap()["content"], "stk_swap_arrowheads")
            .expect("the swap button");
        let click = button["behavior"].as_array().unwrap().iter()
            .find(|b| b["event"] == "click").expect("a click behavior").clone();
        let mut st = AppState::new();
        st.stroke_panel.start_arrowhead = "simple_arrow".into();
        st.stroke_panel.start_arrowhead_scale = 150.0;
        if let Some(action) = click.get("action").and_then(|a| a.as_str()) {
            let _ = dispatch_action(action, &serde_json::Map::new(), &mut st);
        } else {
            run_yaml_effects(click["effects"].as_array().unwrap(), &serde_json::json!({}), &mut st);
        }
        assert_eq!(
            (st.stroke_panel.start_arrowhead.as_str(), st.stroke_panel.end_arrowhead.as_str(),
             st.stroke_panel.start_arrowhead_scale, st.stroke_panel.end_arrowhead_scale),
            ("none", "simple_arrow", 100.0, 150.0));
    }

    #[test]
    fn swap_fill_stroke_via_run_effects() {
        let mut st = make_state_with_colors("ff0000", "0000ff");
        let effects = vec![serde_json::json!({"swap": ["fill_color", "stroke_color"]})];
        run_yaml_effects(&effects, &serde_json::json!({}), &mut st);
        // After swap: fill should be the old stroke color, stroke should be old fill color
        let fill_hex = st.app_default_fill.map(|f| format!("#{}", f.color.to_hex()));
        let stroke_hex = st.app_default_stroke.map(|s| format!("#{}", s.color.to_hex()));
        assert_eq!(fill_hex, Some("#0000ff".to_string()));
        assert_eq!(stroke_hex, Some("#ff0000".to_string()));
    }

    #[test]
    fn swap_fill_stroke_null_fill() {
        let mut st = AppState::new();
        st.app_default_fill = None;
        st.app_default_stroke = Color::from_hex("0000ff").map(|c| Stroke::new(c, 2.0));
        let effects = vec![serde_json::json!({"swap": ["fill_color", "stroke_color"]})];
        run_yaml_effects(&effects, &serde_json::json!({}), &mut st);
        let fill_hex = st.app_default_fill.map(|f| format!("#{}", f.color.to_hex()));
        assert_eq!(fill_hex, Some("#0000ff".to_string()));
        assert!(st.app_default_stroke.is_none());
    }

    /// `swap` reads the SELECTION-AWARE `state.*` the action ctx carries,
    /// exactly as a `set` expression does (the ruling quoted at
    /// `build_appstate_ctx`). It used to read the app defaults alone, so with a
    /// blue-filled rect selected Swap gave black fill and WHITE stroke (the
    /// default fill), while Invert on the same selection read the blue.
    #[test]
    fn swap_reads_the_selection_aware_state_in_the_ctx() {
        let mut st = make_state_with_colors("ffffff", "000000");
        let effects = vec![serde_json::json!({"swap": ["fill_color", "stroke_color"]})];
        let ctx = serde_json::json!({"state": {"fill_color": "#0000ff", "stroke_color": "#000000"}});
        run_yaml_effects(&effects, &ctx, &mut st);
        let fill_hex = st.app_default_fill.map(|f| format!("#{}", f.color.to_hex()));
        let stroke_hex = st.app_default_stroke.map(|s| format!("#{}", s.color.to_hex()));
        assert_eq!(fill_hex, Some("#000000".to_string()));
        assert_eq!(stroke_hex, Some("#0000ff".to_string()), "the stroke takes the selection's fill");
    }

    /// `toggle: <key>` flips a boolean app-state field. This runner had no
    /// `toggle` arm, so `toggle_fill_on_top` (`actions.yaml`) was a silent
    /// no-op on every dispatch_action route.
    #[test]
    fn toggle_flips_fill_on_top_both_ways() {
        let mut st = AppState::new();
        assert!(st.fill_on_top);
        let effects = vec![serde_json::json!({"toggle": "fill_on_top"})];
        run_yaml_effects(&effects, &serde_json::json!({}), &mut st);
        assert!(!st.fill_on_top, "true -> false");
        run_yaml_effects(&effects, &serde_json::json!({}), &mut st);
        assert!(st.fill_on_top, "false -> true");
    }

    // ── Stroke panel: Dashed-Line checkbox toggles both ways ──────────
    //
    // Regression (DASHFIX). The checkbox fires the canonical paired
    // toggle:
    //   set_panel_state { dashed:        "not panel.dashed" }   (panel scope)
    //   set            { stroke_dashed:  "not state.stroke_dashed" } (global)
    // The `set` reads `state.stroke_dashed` from the panel eval-context.
    // The dock builds that context via build_live_state_map ->
    // build_panel_state_subset("stroke"). Before the fix the subset
    // omitted stroke_dashed, so the read was `not null` == true on every
    // click and the box latched checked (uncheckable). This test builds
    // the context exactly as the dock does so it exercises the real
    // subset, and clicks twice: the second click must clear `dashed`.
    #[test]
    fn stroke_dashed_checkbox_toggles_both_ways() {
        use crate::workspace::dock_panel::{build_live_state_map, build_panel_state_subset};
        let checkbox_effects = [
            serde_json::json!({"set_panel_state": {"key": "dashed", "value": "not panel.dashed"}}),
            serde_json::json!({"set": {"stroke_dashed": "not state.stroke_dashed"}}),
        ];
        // Rebuild the panel state context each click, as a re-render does.
        let build_ctx = |st: &AppState| -> serde_json::Value {
            let state = build_panel_state_subset("stroke", &build_live_state_map(st));
            serde_json::json!({"state": state, "panel": {"dashed": st.stroke_panel.dashed}})
        };

        let mut st = make_state_with_colors("ffffff", "000000");
        assert!(!st.stroke_panel.dashed, "starts undashed");

        // Click 1 — turns dashing on.
        let ctx = build_ctx(&st);
        run_yaml_effects(&checkbox_effects, &ctx, &mut st);
        assert!(st.stroke_panel.dashed, "first click turns dashing on");

        // Click 2 — must turn dashing OFF (the checkbox is un-checkable).
        let ctx = build_ctx(&st);
        run_yaml_effects(&checkbox_effects, &ctx, &mut st);
        assert!(!st.stroke_panel.dashed, "second click must turn dashing off");
    }

    // ── Stroke panel: linked arrowhead-scale mirror ──────────────────
    //
    // LINKSCALE feature 1. The two scale combo boxes carry a generic
    // `event: commit` behavior; when `panel.link_arrowhead_scale` is
    // true, committing one scale mirrors it onto the other (panel +
    // global). render_combo_box's onchange runs the native two-way write
    // (set_stroke_field) then this behavior via run_input_commit_behavior;
    // the tests target that pure helper (the closure needs component
    // context). The shipped YAML carrying the behavior is pinned in the
    // reference bundle test (TestLinkedArrowheadScaleBundle).
    fn start_scale_combo() -> serde_json::Value {
        serde_json::json!({
            "id": "stk_start_arrowhead_scale",
            "type": "combo_box",
            "bind": {"value": "panel.start_arrowhead_scale"},
            "behavior": [{"event": "commit", "effects": [
                {"if": {"condition": "panel.link_arrowhead_scale", "then": [
                    {"set_panel_state": {"key": "end_arrowhead_scale",
                                         "value": "panel.start_arrowhead_scale"}},
                    {"set": {"stroke_end_arrowhead_scale":
                             "panel.start_arrowhead_scale"}},
                ]}},
            ]}],
        })
    }

    #[test]
    fn linked_arrowhead_scale_mirrors_when_linked() {
        let el = start_scale_combo();
        let mut st = make_state_with_colors("ffffff", "000000");
        // Native two-way write already committed the edited scale.
        st.stroke_panel.start_arrowhead_scale = 200.0;
        st.stroke_panel.link_arrowhead_scale = true;
        let render_ctx = serde_json::json!({
            "panel": {"link_arrowhead_scale": true,
                      "start_arrowhead_scale": 100.0,
                      "end_arrowhead_scale": 100.0},
            "state": {},
        });
        run_input_commit_behavior(&el, "start_arrowhead_scale",
                                  &serde_json::json!(200.0), &render_ctx, &mut st);
        assert_eq!(st.stroke_panel.end_arrowhead_scale, 200.0,
                   "linked: the other scale mirrors the edit");
        // The chain highlight must survive a scale edit (feature 2).
        assert!(st.stroke_panel.link_arrowhead_scale,
                "the UI-only link flag is not clobbered by the mirror");
    }

    /// A commit runs a behavior declared under `change`, the synonym
    /// (`widget_commit::COMMIT_EVENTS`): the same mirror, renamed. Before
    /// 2026-11-06 this hook ran `commit` alone, so the Gradient panel's value
    /// widgets, which declare `change`, changed nothing on the web.
    #[test]
    fn a_commit_runs_a_behavior_declared_under_change() {
        let mut el = start_scale_combo();
        for b in el["behavior"].as_array_mut().expect("the combo declares behavior") {
            assert_eq!(b["event"], "commit", "the fixture's own event, so the rename below is a real change");
            b["event"] = serde_json::json!("change");
        }
        assert!(declares_commit_behavior(&el));
        let mut st = make_state_with_colors("ffffff", "000000");
        st.stroke_panel.start_arrowhead_scale = 200.0;
        st.stroke_panel.end_arrowhead_scale = 100.0;
        st.stroke_panel.link_arrowhead_scale = true;
        let render_ctx = serde_json::json!({
            "panel": {"link_arrowhead_scale": true,
                      "start_arrowhead_scale": 100.0,
                      "end_arrowhead_scale": 100.0},
            "state": {},
        });
        run_input_commit_behavior(&el, "start_arrowhead_scale",
                                  &serde_json::json!(200.0), &render_ctx, &mut st);
        assert_eq!(st.stroke_panel.end_arrowhead_scale, 200.0,
                   "a `change` behavior runs on a commit, as a `commit` one does");
    }

    /// A boolean kind's press context carries the NEW checked state as
    /// `event.value`, and the click's modifiers are merged in without
    /// dropping it. Both halves were missing: the dither checkbox wrote null.
    #[test]
    fn a_boolean_press_carries_event_value_through_the_modifiers() {
        let ctx = serde_json::json!({"panel": {"dither": false}});
        let mut c = boolean_press_ctx(&ctx, false);
        assert_eq!(c["event"]["value"], serde_json::json!(true), "unchecked → the press checks");
        assert_eq!(boolean_press_ctx(&ctx, true)["event"]["value"], serde_json::json!(false));
        merge_event_modifiers(&mut c, true, false, false, false);
        assert_eq!(c["event"]["value"], serde_json::json!(true), "the modifiers keep event.value");
        assert_eq!(c["event"]["alt"], serde_json::json!(true));
        assert_eq!(c["panel"]["dither"], serde_json::json!(false), "the rest of the context is untouched");
        let mut bare = serde_json::json!({});
        merge_event_modifiers(&mut bare, false, true, false, false);
        assert_eq!(bare["event"]["shift"], serde_json::json!(true), "no event object: one is made");
        // And the declared param resolves to it at render time.
        let el = serde_json::json!({"type": "checkbox", "behavior": [
            {"event": "change", "action": "x", "params": {"v": "event.value"}}]});
        let r = resolve_click_behaviors(&el, &boolean_press_ctx(&ctx, false), "click");
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].1.get("v"), Some(&serde_json::json!(true)));
    }

    /// On a boolean kind a click runs a behavior declared under `change`
    /// (`PRESS_EVENTS`), and on any other kind it does not.
    #[test]
    fn a_boolean_kinds_click_answers_change_and_no_other_kinds_does() {
        let behavior = serde_json::json!([{"event": "change", "action": "noop_for_test"}]);
        let ctx = serde_json::json!({});
        for kind in ["checkbox", "toggle"] {
            let el = serde_json::json!({"type": kind, "behavior": behavior});
            assert_eq!(resolve_click_behaviors(&el, &ctx, "click").len(), 1, "{kind}");
        }
        for kind in ["button", "icon_button"] {
            let el = serde_json::json!({"type": kind, "behavior": behavior});
            assert_eq!(resolve_click_behaviors(&el, &ctx, "click").len(), 0, "{kind}");
        }
        // The control: a declared click answers on every kind.
        let el = serde_json::json!({"type": "button", "behavior": [{"event": "click", "action": "x"}]});
        assert_eq!(resolve_click_behaviors(&el, &ctx, "click").len(), 1);
    }

    #[test]
    fn linked_arrowhead_scale_independent_when_unlinked() {
        let el = start_scale_combo();
        let mut st = make_state_with_colors("ffffff", "000000");
        st.stroke_panel.start_arrowhead_scale = 200.0;
        st.stroke_panel.end_arrowhead_scale = 100.0;
        st.stroke_panel.link_arrowhead_scale = false;
        let render_ctx = serde_json::json!({
            "panel": {"link_arrowhead_scale": false,
                      "start_arrowhead_scale": 100.0,
                      "end_arrowhead_scale": 100.0},
            "state": {},
        });
        run_input_commit_behavior(&el, "start_arrowhead_scale",
                                  &serde_json::json!(200.0), &render_ctx, &mut st);
        assert_eq!(st.stroke_panel.end_arrowhead_scale, 100.0,
                   "unlinked: the other scale is untouched");
    }

    // ── Stroke panel: scale edit keeps the chain highlight (feature 2) ──
    //
    // The Rust panel refresh (build_live_panel_overrides) re-seeds the
    // stroke panel's weight / cap / join from the selection, but the
    // UI-only link_arrowhead_scale / profile_flipped / dash_align_anchors
    // flags must come from panel state, never the selection — otherwise a
    // scale edit (which re-runs the refresh) drops the highlight. Locks
    // that the refresh reads the live panel flag.
    #[test]
    fn scale_edit_preserves_link_flag_in_panel_ctx() {
        use crate::workspace::dock_panel::build_live_panel_overrides;
        let mut st = make_state_with_colors("ffffff", "000000");
        st.stroke_panel.link_arrowhead_scale = true;
        st.stroke_panel.profile_flipped = true;
        st.stroke_panel.dash_align_anchors = true;
        // Simulate a scale field edit + its apply.
        set_stroke_field(&mut st.stroke_panel, "start_arrowhead_scale",
                         &serde_json::json!(200.0));
        st.apply_stroke_panel_to_selection("start_arrowhead_scale");
        let overrides = build_live_panel_overrides(&st);
        assert_eq!(overrides.get("link_arrowhead_scale"),
                   Some(&serde_json::Value::Bool(true)),
                   "link highlight survives a scale edit");
        assert_eq!(overrides.get("profile_flipped"),
                   Some(&serde_json::Value::Bool(true)));
        assert_eq!(overrides.get("dash_align_anchors"),
                   Some(&serde_json::Value::Bool(true)));
    }

    // ── LINKHILITE: the RENDERED dock ctx must reflect struct truth ───
    //
    // The prior linked-scale pins all assert STRUCT state (sp.end, sp.link)
    // or build_live_panel_overrides in isolation. None reconstruct the
    // ctx the dock actually renders each widget's bind against — the
    // panel_state_defaults map OVERLAID by build_live_panel_overrides,
    // plus the build_panel_state_subset state map — exactly as
    // build_dock_groups assembles it. This pin closes that hole: it
    // replays the reported sequence (chain ON, then commit start scale to
    // 200 through the real native-write + run_input_commit_behavior mirror
    // path) and evaluates each widget's REAL bind expression against the
    // rebuilt render ctx, proving what the two scale combos DISPLAY and
    // whether the chain's `checked: panel.link_arrowhead_scale` stays
    // highlighted. (Confirms the interpreter layer is consistent; the live
    // stale-field lie was a render-timing / controlled-input defect in
    // render_combo_box, fixed separately — see its onchange + input key.)
    fn build_stroke_render_ctx(st: &AppState) -> serde_json::Value {
        use crate::workspace::dock_panel::{
            build_live_panel_overrides, build_live_state_map, build_panel_state_subset,
        };
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace loads");
        // panel_state_defaults(content_id) OVERLAID by the live overrides,
        // gated by contains_key — byte-for-byte how build_dock_groups seeds
        // the panel namespace.
        let mut panel_map: serde_json::Map<String, serde_json::Value> =
            ws.panel_state_defaults("stroke_panel_content").into_iter().collect();
        let overrides = build_live_panel_overrides(st);
        for (k, v) in &overrides {
            if panel_map.contains_key(k) {
                panel_map.insert(k.clone(), v.clone());
            }
        }
        let state = build_panel_state_subset("stroke", &build_live_state_map(st));
        serde_json::json!({ "panel": panel_map, "state": state })
    }

    #[test]
    fn linkhilite_rendered_ctx_reflects_mirror_and_link() {
        let mut st = make_state_with_colors("ffffff", "000000");

        // ── ctx #0: initial render — chain OFF, scales 100/100. ──
        let ctx0 = build_stroke_render_ctx(&st);
        assert_eq!(
            expr::eval("panel.link_arrowhead_scale", &ctx0).to_bool(),
            false, "chain starts unlinked");

        // ── Chain click (stroke.yaml stk_link_arrowhead_scale on_click),
        //    run against the render-time ctx exactly as build_click_handler
        //    does with its ctx_snapshot. ──
        let chain_effects = [
            serde_json::json!({"set_panel_state": {"key": "link_arrowhead_scale",
                "value": "not panel.link_arrowhead_scale"}}),
            serde_json::json!({"set": {"stroke_link_arrowhead_scale":
                "not state.stroke_link_arrowhead_scale"}}),
        ];
        run_yaml_effects(&chain_effects, &ctx0, &mut st);

        // ── ctx #1: render after chain ON — chain must show highlighted. ──
        let ctx1 = build_stroke_render_ctx(&st);
        assert_eq!(
            expr::eval("panel.link_arrowhead_scale", &ctx1).to_bool(),
            true, "chain highlight ON after the click");

        // ── Commit start scale = 200 through the REAL onchange path:
        //    native two-way write + run_input_commit_behavior with the
        //    render-time ctx snapshot (ctx1), as render_combo_box does. ──
        set_stroke_field(&mut st.stroke_panel, "start_arrowhead_scale",
            &serde_json::json!(200.0));
        st.apply_stroke_panel_to_selection("start_arrowhead_scale");
        run_input_commit_behavior(&start_scale_combo(), "start_arrowhead_scale",
            &serde_json::json!(200.0), &ctx1, &mut st);

        // ── ctx #2: the NEXT render pass rebuilds the dock ctx. Assert what
        //    each widget DISPLAYS by evaluating its real bind expression. ──
        let ctx2 = build_stroke_render_ctx(&st);
        let start_disp = expr::eval("panel.start_arrowhead_scale", &ctx2);
        let end_disp = expr::eval("panel.end_arrowhead_scale", &ctx2);
        let chain_disp = expr::eval("panel.link_arrowhead_scale", &ctx2).to_bool();
        assert!(matches!(start_disp, Value::Number(n) if (n - 200.0).abs() < 1e-9),
            "start combo displays 200, got {start_disp:?}");
        assert!(matches!(end_disp, Value::Number(n) if (n - 200.0).abs() < 1e-9),
            "end combo (mirrored sibling) displays 200 — NOT the stale 100, got {end_disp:?}");
        assert!(chain_disp,
            "chain highlight SURVIVES the scale edit (checked binds true)");
    }

    // ── CHAINGLOW: the icon_button highlight must track on→off ────────
    //
    // The Stroke chain toggle (stroke.yaml stk_link_arrowhead_scale,
    // icon_button, `bind.checked: panel.link_arrowhead_scale`) must light its
    // highlight while checked and CLEAR it when unchecked. The highlight is
    // now the `data-checked` attribute + the app stylesheet rule
    // `.jas-icon-button[data-checked="true"]` (see icon_button_check_state),
    // so the decision the button DISPLAYS is exactly the `checked` bool CSS
    // keys on, plus the `--jas-check-bg` color it paints. This pin rebuilds
    // the dock ctx exactly as build_dock_groups does and evaluates that real
    // decision across a full on→OFF cycle: `checked` must flip true then back
    // to false (data-checked "true"→"false" → CSS un-matches → highlight
    // clears, does NOT stick ON), while the resolved color stays constant.
    // The stable `key: "{id}"` means the flip never remounts the node.
    fn chain_toggle_el() -> serde_json::Value {
        // The shipped stroke.yaml element (bind.checked only; no checked_bg
        // → the #505050 default). Pinned in the reference bundle test.
        serde_json::json!({
            "id": "stk_link_arrowhead_scale",
            "type": "icon_button",
            "icon": "chain",
            "bind": { "checked": "panel.link_arrowhead_scale" },
        })
    }

    #[test]
    fn chainglow_icon_button_highlight_tracks_on_off() {
        let el = chain_toggle_el();
        let chain_effects = [
            serde_json::json!({"set_panel_state": {"key": "link_arrowhead_scale",
                "value": "not panel.link_arrowhead_scale"}}),
            serde_json::json!({"set": {"stroke_link_arrowhead_scale":
                "not state.stroke_link_arrowhead_scale"}}),
        ];
        let mut st = make_state_with_colors("ffffff", "000000");

        // ── ctx #0: initial render — chain OFF → data-checked=false, the
        //    stylesheet rule does not match, so no highlight is painted. ──
        let ctx0 = build_stroke_render_ctx(&st);
        let (checked0, bg0) = icon_button_check_state(&el, &ctx0);
        assert!(!checked0, "chain starts unchecked → data-checked=false, no highlight");
        assert_eq!(bg0, "#505050", "checked_bg resolves to the default highlight color");

        // ── Click 1 (enable): data-checked flips true → CSS paints it. ──
        run_yaml_effects(&chain_effects, &ctx0, &mut st);
        let ctx1 = build_stroke_render_ctx(&st);
        let (checked1, bg1) = icon_button_check_state(&el, &ctx1);
        assert!(checked1, "checked true after first enable → data-checked=true, highlight ON");
        assert_eq!(bg1, "#505050", "highlight color unchanged across the toggle");

        // ── Click 2 (disable): data-checked flips back to false — the
        //    highlight CLEARS (the rule un-matches), NOT sticks ON (the
        //    reported bug). No remount: the stable {id} key keeps the same
        //    node; only the attribute value moves. ──
        run_yaml_effects(&chain_effects, &ctx1, &mut st);
        let ctx2 = build_stroke_render_ctx(&st);
        let (checked2, bg2) = icon_button_check_state(&el, &ctx2);
        assert!(!checked2, "checked back to false → data-checked=false, highlight CLEARS");
        assert_eq!(bg2, "#505050", "highlight color still resolvable (just not painted)");
    }

    // ── radio widget: on_check partitioning ───────────────────
    //
    // render_radio returns a Dioxus Element (needs component context), so
    // the headless test target is the pure partitioning helper that the
    // click handler delegates to. It mirrors the dialog arm of
    // effects.rs::set_by_scoped_target for the live dialog signal.

    #[test]
    fn radio_on_check_routes_dialog_set_to_dialog_writes() {
        // The Scale dialog's Uniform radio: `on_check: [{ set: { dialog.uniform:
        // "true" } }]`. The value is an expression STRING and must evaluate to
        // a bool, and the dialog.<field> target must be pulled out as a live
        // dialog write (not left as a residual AppState effect).
        let on_check = vec![serde_json::json!({
            "set": { "dialog.uniform": "true" }
        })];
        let (dialog_writes, other) =
            partition_on_check_effects(&on_check, &serde_json::json!({}));
        assert_eq!(dialog_writes.len(), 1);
        assert_eq!(dialog_writes[0].0, "uniform");
        assert_eq!(dialog_writes[0].1, serde_json::json!(true));
        assert!(other.is_empty(), "dialog.* set must not leak into AppState effects");

        // The Non-Uniform sibling flips it back via the "false" expression.
        let on_check = vec![serde_json::json!({
            "set": { "dialog.uniform": "false" }
        })];
        let (dialog_writes, _) =
            partition_on_check_effects(&on_check, &serde_json::json!({}));
        assert_eq!(dialog_writes[0].1, serde_json::json!(false));
    }

    #[test]
    fn radio_on_check_keeps_non_dialog_effects_as_residual() {
        // A non-dialog set key stays in the residual effects list (routed
        // through the AppState runner), while the dialog.* key is extracted.
        let on_check = vec![serde_json::json!({
            "set": { "dialog.uniform": "true", "state.scale_uniform": "true" }
        })];
        let (dialog_writes, other) =
            partition_on_check_effects(&on_check, &serde_json::json!({}));
        assert_eq!(dialog_writes.len(), 1);
        assert_eq!(dialog_writes[0].0, "uniform");
        assert_eq!(other.len(), 1);
        let residual = other[0].get("set").and_then(|v| v.as_object()).unwrap();
        assert!(residual.contains_key("state.scale_uniform"));
        assert!(!residual.contains_key("dialog.uniform"));
    }

    // ── Phase 3: Group A toggle actions ───────────────────────
    //
    // These build a minimal AppState with some top-level layers, dispatch
    // the action name (which falls through to the YAML effects catalog),
    // and verify the layers' common.visibility / common.locked changed.

    use crate::geometry::element::{Element, LayerElem, CommonProps, Visibility};

    fn make_state_with_layers(layers: Vec<(String, Visibility, bool)>) -> AppState {
        use crate::workspace::app_state::TabState;
        let mut st = AppState::new();
        // Ensure there's at least one tab (AppState::new may return empty tabs)
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        let doc_layers: Vec<Element> = layers.into_iter().map(|(name, vis, locked)| {
            Element::Layer(LayerElem {
                children: Vec::new(),
                isolated_blending: false,
                knockout_group: false,
                common: CommonProps {
                    opacity: 1.0,
                    mode: crate::geometry::element::BlendMode::Normal,
                    transform: None,
                    locked,
                    visibility: vis,
                    mask: None,
                    tool_origin: None,
                    name: Some(name),
                    id: None,
                },
                color: None,
            })
        }).collect();
        let mut new_doc = st.tabs[st.active_tab].model.document().clone();
        new_doc.layers = doc_layers;
        st.tabs[st.active_tab].model.set_document_for_test(new_doc);
        st
    }

    fn tab_layer(st: &AppState, idx: usize) -> &LayerElem {
        match &st.tabs[st.active_tab].model.document().layers[idx] {
            Element::Layer(le) => le,
            _ => panic!("expected Layer at {}", idx),
        }
    }

    #[test]
    fn toggle_all_layers_visibility_any_visible_all_become_invisible() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
            ("B".into(), Visibility::Invisible, false),
        ]);
        let params = serde_json::Map::new();
        dispatch_action("toggle_all_layers_visibility", &params, &mut st);
        assert_eq!(tab_layer(&st, 0).common.visibility, Visibility::Invisible);
        assert_eq!(tab_layer(&st, 1).common.visibility, Visibility::Invisible);
    }

    #[test]
    fn toggle_all_layers_visibility_all_invisible_become_preview() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Invisible, false),
            ("B".into(), Visibility::Invisible, false),
        ]);
        let params = serde_json::Map::new();
        dispatch_action("toggle_all_layers_visibility", &params, &mut st);
        assert_eq!(tab_layer(&st, 0).common.visibility, Visibility::Preview);
        assert_eq!(tab_layer(&st, 1).common.visibility, Visibility::Preview);
    }

    #[test]
    fn toggle_all_layers_outline_any_preview_become_outline() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
            ("B".into(), Visibility::Outline, false),
        ]);
        let params = serde_json::Map::new();
        dispatch_action("toggle_all_layers_outline", &params, &mut st);
        assert_eq!(tab_layer(&st, 0).common.visibility, Visibility::Outline);
        assert_eq!(tab_layer(&st, 1).common.visibility, Visibility::Outline);
    }

    #[test]
    fn toggle_all_layers_outline_all_outline_become_preview() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Outline, false),
            ("B".into(), Visibility::Outline, false),
        ]);
        let params = serde_json::Map::new();
        dispatch_action("toggle_all_layers_outline", &params, &mut st);
        assert_eq!(tab_layer(&st, 0).common.visibility, Visibility::Preview);
        assert_eq!(tab_layer(&st, 1).common.visibility, Visibility::Preview);
    }

    #[test]
    fn toggle_all_layers_lock_any_unlocked_all_become_locked() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
            ("B".into(), Visibility::Preview, true),
        ]);
        let params = serde_json::Map::new();
        dispatch_action("toggle_all_layers_lock", &params, &mut st);
        assert!(tab_layer(&st, 0).common.locked);
        assert!(tab_layer(&st, 1).common.locked);
    }

    #[test]
    fn toggle_all_layers_lock_all_locked_become_unlocked() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, true),
            ("B".into(), Visibility::Preview, true),
        ]);
        let params = serde_json::Map::new();
        dispatch_action("toggle_all_layers_lock", &params, &mut st);
        assert!(!tab_layer(&st, 0).common.locked);
        assert!(!tab_layer(&st, 1).common.locked);
    }

    #[test]
    fn dispatch_action_supplies_action_param_defaults_when_caller_omits() {
        // Ensures dispatch_action populates `param.<name>` with the
        // action spec's `default` value for each param the caller
        // didn't supply -- so effects like
        //   doc.zoom.apply: { anchor_x: "param.anchor_x" }
        // see the spec default (-1 = viewport center for zoom_in)
        // instead of Null (which eval_number coerces to 0.0, putting
        // the anchor at the canvas's upper-left corner).
        let mut st = make_state_with_layers(vec![
            ("L1".into(), Visibility::Preview, false),
        ]);
        let tab = &mut st.tabs[st.active_tab];
        tab.model.viewport_w    = 800.0;
        tab.model.viewport_h    = 600.0;
        tab.model.zoom_level    = 1.0;
        // Place the doc origin somewhere obviously off-center; the
        // pre-fix code anchored at (0, 0) so view_offset would shift
        // to a value derived from that anchor and we could check.
        tab.model.view_offset_x = 94.0;
        tab.model.view_offset_y = -96.0;

        let params = serde_json::Map::new();
        dispatch_action("zoom_in", &params, &mut st);

        let m = &st.tabs[st.active_tab].model;
        // Anchor at viewport center (400, 300): the document point
        // currently under (400, 300) must remain under (400, 300)
        // after the zoom. Pre-fix this would have anchored at (0, 0)
        // and the doc point under viewport center would have shifted.
        let doc_under_center = (
            (400.0 - m.view_offset_x) / m.zoom_level,
            (300.0 - m.view_offset_y) / m.zoom_level,
        );
        // Pre-zoom: doc point under (400,300) = (306, 396).
        assert!(
            (doc_under_center.0 - 306.0).abs() < 0.5
            && (doc_under_center.1 - 396.0).abs() < 0.5,
            "viewport-center anchor not preserved: doc point under \
             screen (400, 300) is now {:?} (expected ≈ (306, 396)); \
             view_offset=({}, {}), zoom={}",
            doc_under_center,
            m.view_offset_x, m.view_offset_y, m.zoom_level,
        );
    }

    // ── Action dispatch routing Model-level doc.* effects ──────
    //
    // Actions like fit_active_artboard / zoom_to_actual_size are
    // dispatched from menubar / shortcuts via dispatch_action, NOT via
    // a tool's on_event. Their effect lists contain `doc.zoom.*` keys
    // that live in effects.rs (Model dispatch), not in renderer.rs's
    // own AppState handlers. Without a fallback that bridges the two,
    // these actions are silently no-ops -- visible to the user as
    // Cmd+0 doing nothing and the Hand-icon dblclick doing nothing.

    #[test]
    fn fit_active_artboard_action_changes_view_state() {
        // Default tab has at least one artboard (per the at-least-one
        // invariant) and zoom_level = 1.0 with view_offset_x/y = 0.
        // Set a known viewport so the fit math has something to work
        // with, then dispatch the action and assert the model's view
        // state actually changed -- the specific output isn't the
        // point; that the model was touched at all is what proves the
        // doc.zoom.fit_rect dispatch reached effects.rs.
        let mut st = make_state_with_layers(vec![
            ("L1".into(), Visibility::Preview, false),
        ]);
        let tab = &mut st.tabs[st.active_tab];
        tab.model.viewport_w = 800.0;
        tab.model.viewport_h = 600.0;
        tab.model.zoom_level    = 0.5;
        tab.model.view_offset_x = 999.0;
        tab.model.view_offset_y = 999.0;

        let params = serde_json::Map::new();
        dispatch_action("fit_active_artboard", &params, &mut st);

        let m = &st.tabs[st.active_tab].model;
        let touched = m.zoom_level != 0.5
            || m.view_offset_x != 999.0
            || m.view_offset_y != 999.0;
        assert!(
            touched,
            "fit_active_artboard must mutate Model view state \
             (zoom={}, off=({},{}))",
            m.zoom_level, m.view_offset_x, m.view_offset_y,
        );
    }

    // ── OP_LOG.md §9: dispatch_action names its transaction ─────────
    //
    // dispatch_action → run_yaml_effects_named is the primary action surface
    // (menu / keyboard / panel). Before §9 it called run_yaml_effects with no
    // action name, so every undoable menu/keyboard/panel transaction committed
    // with name=None — the legibility hole §9 closes for ALL actions, not just
    // the three op-journaled verbs. This pins that a YAML action dispatched
    // through dispatch_action commits a transaction NAMED with its action verb.
    #[test]
    fn dispatch_action_names_the_committed_transaction() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
        ]);
        let before = st.tabs[st.active_tab].model.journal().len();
        // `new_layer` is a YAML action (snapshot + doc.create_layer +
        // doc.insert_at) routed through the catalog fallback — not a hardcoded
        // handler — so it exercises the run_yaml_effects_named path.
        let params = serde_json::Map::new();
        dispatch_action("new_layer", &params, &mut st);

        let model = &st.tabs[st.active_tab].model;
        // The action committed exactly one new transaction...
        assert_eq!(model.journal().len(), before + 1,
            "new_layer commits one transaction");
        // ...named with its action verb (the §9 invariant for the primary
        // action surface).
        assert_eq!(model.journal().last().and_then(|t| t.name.as_deref()),
            Some("new_layer"),
            "dispatch_action stamps the transaction with the action name");
        // And it is a real undoable step.
        assert!(model.can_undo(), "new_layer is undoable");
    }

    // OP_LOG.md §9 Phase P1 — production-route proof for the print-config
    // setters. Drives the REAL renderer.rs production handler
    // (`run_yaml_effects_named`) for a representative print-config verb against a
    // real AppState/Model, and asserts:
    //   (1) the committed Transaction journals the verb op with the RESOLVED
    //       field + value (the production eval → literal path, NOT the YAML
    //       expr string) and EMPTY targets (document-global config);
    //   (2) checkpoint_equivalence: replaying the journaled op via `op_apply`
    //       from a fresh copy of the pre-edit document is byte-identical to the
    //       live snapshot-path document. This proves the production param-
    //       building matches what replay expects.
    // This is the production-side counterpart to the operations-fixture proof in
    // cross_language_test.rs (which drives op_apply directly via the harness).
    #[test]
    fn production_route_journals_print_config_setter() {
        use crate::geometry::test_json::document_to_test_json;
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
        ]);
        // Snapshot the pre-edit document so we can replay the journal onto a
        // fresh copy for the checkpoint_equivalence gate.
        let pre_doc = st.tabs[st.active_tab].model.document().clone();
        let before = st.tabs[st.active_tab].model.journal().len();

        // Mirror the real `document_setup_confirm` action: a `snapshot` opens
        // the txn, then the field setter runs through the production handler.
        // `run_yaml_effects_named` owns + names + commits the transaction.
        let eval_ctx = serde_json::json!({});
        let effects = vec![
            serde_json::json!("snapshot"),
            serde_json::json!({
                "doc.set_document_setup_field": { "field": "grid_size", "value": "42" }
            }),
        ];
        run_yaml_effects_named(&effects, &eval_ctx, &mut st, Some("document_setup_confirm"));

        let model = &st.tabs[st.active_tab].model;
        // (1a) exactly one new, named transaction.
        assert_eq!(model.journal().len(), before + 1,
            "the print-config action commits one transaction");
        let txn = model.journal().last().expect("a committed transaction");
        assert_eq!(txn.name.as_deref(), Some("document_setup_confirm"),
            "the transaction is named with its action verb");
        // (1b) it journals the verb op with the RESOLVED field + value.
        assert_eq!(txn.ops.len(), 1, "exactly one print-config op journaled");
        let op = &txn.ops[0];
        assert_eq!(op.op, "set_document_setup_field", "the journaled verb");
        assert_eq!(op.params["field"], serde_json::json!("grid_size"),
            "the resolved field name");
        // The YAML value "42" is a STRING expr; the production path evaluates it
        // to the number 42 and journals that RESOLVED literal (replay has no
        // eval context, so the param MUST be the literal, not the expr string).
        assert_eq!(op.params["value"], serde_json::json!(42),
            "the journaled value is the RESOLVED literal, not the YAML expr");
        // (1c) document-global config ⇒ empty targets.
        assert!(op.targets.is_empty(),
            "print-config ops carry empty targets (document-global)");
        // The mutation actually landed.
        assert_eq!(model.document().document_setup.grid_size, 42.0,
            "grid_size was set on the live document");

        // (2) checkpoint_equivalence: replay the journal op from the pre-edit
        // document and byte-compare to the live snapshot-path document.
        let snapshot_doc = document_to_test_json(model.document());
        let mut replay = crate::document::model::Model::new(pre_doc, None);
        for t in model.journal() {
            for o in &t.ops {
                crate::document::op_apply::op_apply(&mut replay, &o.params)
                    .expect("journal replay: journals only contain succeeded ops");
            }
        }
        let replay_doc = document_to_test_json(replay.document());
        assert_eq!(replay_doc, snapshot_doc,
            "checkpoint_equivalence: journal replay == snapshot path");
    }

    // OP_LOG.md §9 Phase P2 — production-route proofs for the artboard doc.*
    // setters. These drive the REAL renderer.rs production handler
    // (`run_yaml_effects_named`) for representative artboard verbs against a real
    // AppState/Model carrying two known-id artboards, and assert (per verb):
    //   (1) the committed Transaction journals the verb op with the RESOLVED
    //       params (the production eval → literal path, NOT the YAML expr string)
    //       and the ARTBOARD-ID targets (set_artboard_field → [id];
    //       delete_artboard_by_id → [deleted id]);
    //   (2) checkpoint_equivalence: replaying the journaled op via `op_apply`
    //       from a fresh copy of the pre-edit document is byte-identical to the
    //       live snapshot-path document.
    // Counterpart to the operations-fixture proof in cross_language_test.rs
    // (which drives op_apply directly via the harness).

    /// Build an AppState whose active document carries two artboards with known
    /// ids ("ab1", "ab2"), so the production artboard verbs have something to
    /// write. Re-uses make_state_with_layers for the tab/layer scaffolding.
    fn make_state_with_two_artboards() -> AppState {
        use crate::document::artboard::Artboard;
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
        ]);
        let mut new_doc = st.tabs[st.active_tab].model.document().clone();
        new_doc.artboards = vec![
            Artboard::default_with_id("ab1".into()),
            Artboard::default_with_id("ab2".into()),
        ];
        st.tabs[st.active_tab].model.set_document_for_test(new_doc);
        st
    }

    /// Replay the whole journal onto a fresh model seeded from `pre_doc` and
    /// byte-compare to the live document — the checkpoint_equivalence gate.
    fn assert_artboard_checkpoint_equivalence(
        st: &AppState,
        pre_doc: crate::document::document::Document,
    ) {
        use crate::geometry::test_json::document_to_test_json;
        let model = &st.tabs[st.active_tab].model;
        let snapshot_doc = document_to_test_json(model.document());
        let mut replay = crate::document::model::Model::new(pre_doc, None);
        for t in model.journal() {
            for o in &t.ops {
                crate::document::op_apply::op_apply(&mut replay, &o.params)
                    .expect("journal replay: journals only contain succeeded ops");
            }
        }
        let replay_doc = document_to_test_json(replay.document());
        assert_eq!(replay_doc, snapshot_doc,
            "checkpoint_equivalence: journal replay == snapshot path");
    }

    #[test]
    fn production_route_journals_set_artboard_field() {
        let mut st = make_state_with_two_artboards();
        let pre_doc = st.tabs[st.active_tab].model.document().clone();
        let before = st.tabs[st.active_tab].model.journal().len();

        // Mirror artboard_options_confirm: a `snapshot` opens the txn, then the
        // field setter runs through the production handler. The YAML `value` and
        // `id` are STRING exprs (the production eval resolves them to literals).
        let eval_ctx = serde_json::json!({});
        let effects = vec![
            serde_json::json!("snapshot"),
            serde_json::json!({
                "doc.set_artboard_field": { "id": "'ab2'", "field": "x", "value": "100" }
            }),
        ];
        run_yaml_effects_named(&effects, &eval_ctx, &mut st, Some("artboard_options_confirm"));

        let model = &st.tabs[st.active_tab].model;
        assert_eq!(model.journal().len(), before + 1,
            "the artboard action commits one transaction");
        let txn = model.journal().last().expect("a committed transaction");
        assert_eq!(txn.name.as_deref(), Some("artboard_options_confirm"));
        assert_eq!(txn.ops.len(), 1, "exactly one artboard op journaled");
        let op = &txn.ops[0];
        assert_eq!(op.op, "set_artboard_field");
        assert_eq!(op.params["id"], serde_json::json!("ab2"),
            "the resolved artboard id (not the expr string)");
        assert_eq!(op.params["field"], serde_json::json!("x"));
        // "100" is a STRING expr; production evals it to the number 100 and
        // journals that RESOLVED literal (replay has no eval context).
        assert_eq!(op.params["value"], serde_json::json!(100),
            "the journaled value is the RESOLVED literal, not the YAML expr");
        // P2 targets model: the artboard id(s) written.
        assert_eq!(op.targets, vec!["ab2".to_string()],
            "set_artboard_field targets carry the written artboard id");
        // The mutation landed on the right artboard.
        let ab2 = model.document().artboards.iter().find(|a| a.id == "ab2").unwrap();
        assert_eq!(ab2.x, 100.0);

        assert_artboard_checkpoint_equivalence(&st, pre_doc);
    }

    #[test]
    fn production_route_journals_delete_artboard_by_id() {
        let mut st = make_state_with_two_artboards();
        let pre_doc = st.tabs[st.active_tab].model.document().clone();
        let before = st.tabs[st.active_tab].model.journal().len();

        let eval_ctx = serde_json::json!({});
        let effects = vec![
            serde_json::json!("snapshot"),
            serde_json::json!({ "doc.delete_artboard_by_id": "'ab1'" }),
        ];
        run_yaml_effects_named(&effects, &eval_ctx, &mut st, Some("delete_artboard_from_dialog"));

        let model = &st.tabs[st.active_tab].model;
        assert_eq!(model.journal().len(), before + 1);
        let txn = model.journal().last().expect("a committed transaction");
        assert_eq!(txn.ops.len(), 1, "exactly one delete op journaled");
        let op = &txn.ops[0];
        assert_eq!(op.op, "delete_artboard_by_id");
        assert_eq!(op.params["id"], serde_json::json!("ab1"),
            "the resolved artboard id");
        assert_eq!(op.targets, vec!["ab1".to_string()],
            "delete targets carry the deleted artboard id");
        assert_eq!(model.document().artboards.len(), 1);
        assert_eq!(model.document().artboards[0].id, "ab2");

        assert_artboard_checkpoint_equivalence(&st, pre_doc);
    }

    #[test]
    fn production_route_set_artboard_options_field_empty_targets() {
        let mut st = make_state_with_two_artboards();
        let pre_doc = st.tabs[st.active_tab].model.document().clone();

        // The default is `true`; set `false` so the edit is a real change (a
        // no-net-change txn would be dropped by the commit-time no-op rule).
        let eval_ctx = serde_json::json!({});
        let effects = vec![
            serde_json::json!("snapshot"),
            serde_json::json!({
                "doc.set_artboard_options_field": { "field": "fade_region_outside_artboard", "value": "false" }
            }),
        ];
        run_yaml_effects_named(&effects, &eval_ctx, &mut st, Some("artboard_options_confirm"));

        let model = &st.tabs[st.active_tab].model;
        let txn = model.journal().last().expect("a committed transaction");
        assert_eq!(txn.ops.len(), 1);
        let op = &txn.ops[0];
        assert_eq!(op.op, "set_artboard_options_field");
        assert_eq!(op.params["value"], serde_json::json!(false),
            "the resolved bool literal");
        // Document-global config ⇒ empty targets.
        assert!(op.targets.is_empty(),
            "set_artboard_options_field carries empty targets (document-global)");
        assert!(!model.document().artboard_options.fade_region_outside_artboard);

        assert_artboard_checkpoint_equivalence(&st, pre_doc);
    }

    // OP_LOG.md §9 Phase P3 — production-route proofs for the TWO id-minting
    // artboard verbs (`create_artboard` / `duplicate_artboard`). These drive the
    // REAL renderer.rs production handler (`run_yaml_effects_named`) against a
    // real AppState/Model and assert the VALUE-IN-OP id strategy end to end:
    //   (1) the committed Transaction journals the verb op carrying a LITERAL
    //       id/new_id (a base36 string, NOT a YAML expr) plus RESOLVED params
    //       (fields / name / offsets), with targets == [new_id];
    //   (2) the live document has the new artboard with that exact id;
    //   (3) checkpoint_equivalence: replaying the journal from a fresh copy of the
    //       PRE-edit document is byte-identical to the live (minted) document —
    //       proving the captured-id replay reproduces the entropic mint without
    //       re-minting. (op_apply NEVER taps entropy on replay.)
    // Counterpart to the operations-fixture proof in cross_language_test.rs.

    /// True iff `s` is a plausible minted artboard id: a non-empty base36 token
    /// that is NOT a leftover YAML expr (no quotes / spaces / `doc.` / parens).
    /// The production path must journal the MINTED literal, never the expr string.
    fn looks_like_minted_id(s: &str) -> bool {
        !s.is_empty()
            && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    }

    #[test]
    fn production_route_journals_create_artboard() {
        let mut st = make_state_with_two_artboards();
        let pre_doc = st.tabs[st.active_tab].model.document().clone();
        let before = st.tabs[st.active_tab].model.journal().len();
        let count_before = pre_doc.artboards.len();

        // Mirror the real `new_artboard` action: a `snapshot` opens the txn, then
        // create_artboard mints an id (production entropy) and journals it as a
        // LITERAL. The `x`/`name` field values are STRING exprs (production evals
        // them to literals before journaling).
        let eval_ctx = serde_json::json!({});
        let effects = vec![
            serde_json::json!("snapshot"),
            serde_json::json!({
                "doc.create_artboard": { "name": "'Cover'", "x": "500", "width": "400" }
            }),
        ];
        run_yaml_effects_named(&effects, &eval_ctx, &mut st, Some("new_artboard"));

        let model = &st.tabs[st.active_tab].model;
        assert_eq!(model.journal().len(), before + 1,
            "create_artboard commits one transaction");
        let txn = model.journal().last().expect("a committed transaction");
        assert_eq!(txn.name.as_deref(), Some("new_artboard"));
        assert_eq!(txn.ops.len(), 1, "exactly one create op journaled");
        let op = &txn.ops[0];
        assert_eq!(op.op, "create_artboard");
        // (1) the op carries a LITERAL minted id, not an expr.
        let minted = op.params["id"].as_str().expect("id is a string literal");
        assert!(looks_like_minted_id(minted),
            "the journaled id is a MINTED literal, not a YAML expr: {minted:?}");
        // RESOLVED field overrides (the production eval → literal path).
        assert_eq!(op.params["fields"]["name"], serde_json::json!("Cover"),
            "the resolved name field (not the expr string)");
        assert_eq!(op.params["fields"]["x"], serde_json::json!(500),
            "the resolved x field (RESOLVED literal, not the YAML expr)");
        assert_eq!(op.params["fields"]["width"], serde_json::json!(400));
        // targets carry the created artboard id.
        assert_eq!(op.targets, vec![minted.to_string()],
            "create targets carry the new artboard id");
        // (2) the live document has the new artboard with that id + fields.
        assert_eq!(model.document().artboards.len(), count_before + 1);
        let created = model.document().artboards.iter()
            .find(|a| a.id == minted).expect("the created artboard is in the doc");
        assert_eq!(created.name, "Cover");
        assert_eq!(created.x, 500.0);
        assert_eq!(created.width, 400.0);

        // (3) checkpoint_equivalence: replay from the pre-edit doc reproduces the
        // live (minted) doc byte-identically — the captured-id replay matches the
        // minted-id production (replay never re-mints).
        assert_artboard_checkpoint_equivalence(&st, pre_doc);
    }

    #[test]
    fn production_route_journals_duplicate_artboard() {
        let mut st = make_state_with_two_artboards();
        // Make ab1 distinctive so we can prove the clone copied source geometry.
        {
            let mut d = st.tabs[st.active_tab].model.document().clone();
            if let Some(ab) = d.artboards.iter_mut().find(|a| a.id == "ab1") {
                ab.x = 10.0;
                ab.y = 20.0;
                ab.width = 333.0;
            }
            st.tabs[st.active_tab].model.set_document_for_test(d);
        }
        // Snapshot the pre-edit document AFTER the setup write, so replay starts
        // from the same baseline the live edit does.
        let pre_doc = st.tabs[st.active_tab].model.document().clone();
        let before = st.tabs[st.active_tab].model.journal().len();
        let count_before = pre_doc.artboards.len();

        // Mirror the real `duplicate_artboard` action: { id, offset_x, offset_y }.
        let eval_ctx = serde_json::json!({});
        let effects = vec![
            serde_json::json!("snapshot"),
            serde_json::json!({
                "doc.duplicate_artboard": { "id": "'ab1'", "offset_x": "5", "offset_y": "7" }
            }),
        ];
        run_yaml_effects_named(&effects, &eval_ctx, &mut st, Some("duplicate_artboard"));

        let model = &st.tabs[st.active_tab].model;
        assert_eq!(model.journal().len(), before + 1,
            "duplicate_artboard commits one transaction");
        let txn = model.journal().last().expect("a committed transaction");
        assert_eq!(txn.name.as_deref(), Some("duplicate_artboard"));
        assert_eq!(txn.ops.len(), 1, "exactly one duplicate op journaled");
        let op = &txn.ops[0];
        assert_eq!(op.op, "duplicate_artboard");
        // The source id is the resolved literal, not the expr.
        assert_eq!(op.params["id"], serde_json::json!("ab1"),
            "the resolved source id");
        // (1) the op carries a LITERAL minted new_id, not an expr.
        let minted = op.params["new_id"].as_str().expect("new_id is a string literal");
        assert!(looks_like_minted_id(minted),
            "the journaled new_id is a MINTED literal, not a YAML expr: {minted:?}");
        assert_ne!(minted, "ab1", "the duplicate gets a fresh id");
        // RESOLVED derived name + offsets are journaled as literals.
        assert!(op.params["name"].as_str().expect("name literal").starts_with("Artboard "),
            "the RESOLVED next-artboard name is journaled (not re-derived on replay)");
        assert_eq!(op.params["offset_x"], serde_json::json!(5.0),
            "the resolved offset_x literal");
        assert_eq!(op.params["offset_y"], serde_json::json!(7.0),
            "the resolved offset_y literal");
        // targets carry the new (duplicated) artboard id.
        assert_eq!(op.targets, vec![minted.to_string()],
            "duplicate targets carry the new artboard id");
        // (2) the live document has the clone with copied geometry + offset.
        assert_eq!(model.document().artboards.len(), count_before + 1);
        let dup = model.document().artboards.iter()
            .find(|a| a.id == minted).expect("the duplicated artboard is in the doc");
        assert_eq!(dup.x, 15.0, "source x (10) + offset_x (5)");
        assert_eq!(dup.y, 27.0, "source y (20) + offset_y (7)");
        assert_eq!(dup.width, 333.0, "source width copied");

        // (3) checkpoint_equivalence: replay from the pre-edit doc reproduces the
        // live minted doc byte-identically.
        assert_artboard_checkpoint_equivalence(&st, pre_doc);
    }

    // OP_LOG.md §9 Phase P4 — production-route proofs for the structural
    // tree-mutation verbs. These drive the REAL renderer.rs production handler
    // (`dispatch_action` → `run_yaml_effects_named`) for the COMPOSITE actions
    // against a real AppState/Model, and assert (per action):
    //   (1) the committed Transaction journals the structural op(s) — crucially,
    //       the composites journal as ONE insert op (the preceding clone_at /
    //       create_layer binders are NON-JOURNALED — they only bind ctx values);
    //   (2) the live document reflects the mutation;
    //   (3) checkpoint_equivalence: replaying the journal via `op_apply` from a
    //       fresh copy of the pre-edit document is byte-identical to the live
    //       snapshot-path document — INCLUDING the inserted element with its
    //       value-in-op id, the heart of P4.
    // Counterpart to the operations-fixture proof in cross_language_test.rs.

    /// `duplicate_layer_selection` = `clone_at` (NON-JOURNALED ctx binder) →
    /// `insert_after` (the ONLY journaled op). Per duplicated path it journals
    /// exactly ONE `insert_after` op carrying the WHOLE clone element as literal
    /// JSON (value-in-op). Proves the clone_at binder journals NOTHING.
    #[test]
    fn production_route_duplicate_layer_selection_journals_one_insert_after() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
            ("B".into(), Visibility::Preview, false),
        ]);
        // Select the second layer (path [1]) so duplicate inserts one clone.
        st.panel_selections_mut().unwrap().layers = vec![vec![1]];
        let pre_doc = st.tabs[st.active_tab].model.document().clone();
        let before = st.tabs[st.active_tab].model.journal().len();

        let params = serde_json::Map::new();
        dispatch_action("duplicate_layer_selection", &params, &mut st);

        let model = &st.tabs[st.active_tab].model;
        // (1) exactly one new, named transaction journaling exactly ONE op...
        assert_eq!(model.journal().len(), before + 1,
            "duplicate_layer_selection commits one transaction");
        let txn = model.journal().last().expect("a committed transaction");
        assert_eq!(txn.name.as_deref(), Some("duplicate_layer_selection"));
        // ...and that ONE op is the insert_after — the clone_at binder is
        // NON-JOURNALED (it only binds the clone JSON into ctx).
        assert_eq!(txn.ops.len(), 1,
            "exactly ONE op journaled (clone_at is non-journaled; only insert_after journals)");
        let op = &txn.ops[0];
        assert_eq!(op.op, "insert_after", "the journaled verb is insert_after");
        // The op carries the WHOLE element as literal JSON (value-in-op): it must
        // deserialize back to a valid Element (a Layer named "B").
        let carried: crate::geometry::element::Element =
            serde_json::from_value(op.params["element"].clone())
                .expect("the op carries a deserializable element (value-in-op)");
        let carried_name = match &carried {
            crate::geometry::element::Element::Layer(le) => le.name().to_string(),
            other => panic!("expected the carried element to be a Layer, got {other:?}"),
        };
        assert_eq!(carried_name, "B", "the carried element is the clone of layer B");
        // targets carry the inserted element id ONLY when it has one. The clone of
        // an id-less layer B is id-less, so targets is empty (Fork 4 metadata; the
        // byte-gate ignores it).
        assert_eq!(op.targets, carried.common().id.clone().into_iter().collect::<Vec<_>>(),
            "targets carry the inserted element id when set, else empty");
        // (2) the live doc has the duplicate: A, B, B.
        let layers = &model.document().layers;
        assert_eq!(layers.len(), 3);
        assert_eq!(tab_layer(&st, 0).name(), "A");
        assert_eq!(tab_layer(&st, 1).name(), "B");
        assert_eq!(tab_layer(&st, 2).name(), "B");
        // (3) checkpoint_equivalence.
        assert_artboard_checkpoint_equivalence(&st, pre_doc);
    }

    /// `new_layer` = `create_layer` (NON-JOURNALED deterministic Layer factory,
    /// bound as ctx JSON) → `insert_at` (the ONLY journaled op). Journals exactly
    /// ONE `insert_at` op carrying the created Layer as literal JSON. Proves the
    /// create_layer binder journals NOTHING.
    #[test]
    fn production_route_new_layer_journals_one_insert_at() {
        let mut st = make_state_with_layers(vec![
            ("Layer 1".into(), Visibility::Preview, false),
        ]);
        st.panel_selections_mut().unwrap().layers = vec![];
        let pre_doc = st.tabs[st.active_tab].model.document().clone();
        let before = st.tabs[st.active_tab].model.journal().len();

        let params = serde_json::Map::new();
        dispatch_action("new_layer", &params, &mut st);

        let model = &st.tabs[st.active_tab].model;
        // (1) exactly one new, named transaction journaling exactly ONE op...
        assert_eq!(model.journal().len(), before + 1,
            "new_layer commits one transaction");
        let txn = model.journal().last().expect("a committed transaction");
        assert_eq!(txn.name.as_deref(), Some("new_layer"));
        // ...and that ONE op is insert_at — create_layer is NON-JOURNALED.
        assert_eq!(txn.ops.len(), 1,
            "exactly ONE op journaled (create_layer is non-journaled; only insert_at journals)");
        let op = &txn.ops[0];
        assert_eq!(op.op, "insert_at", "the journaled verb is insert_at");
        // The op carries the created Layer as literal JSON (value-in-op).
        let carried: crate::geometry::element::Element =
            serde_json::from_value(op.params["element"].clone())
                .expect("the op carries a deserializable element (value-in-op)");
        assert!(matches!(carried, crate::geometry::element::Element::Layer(_)),
            "the carried element is a Layer (from the create_layer factory)");
        // (2) the live doc has the new auto-named layer at the end.
        let layers = &model.document().layers;
        assert_eq!(layers.len(), 2);
        assert_eq!(tab_layer(&st, 1).name(), "Layer 2");
        // (3) checkpoint_equivalence.
        assert_artboard_checkpoint_equivalence(&st, pre_doc);
    }

    /// `delete_layer_selection` routes its `doc.delete_at` per path through
    /// op_apply. Drives the composite and proves the deletes journal as
    /// `delete_at` ops + the gate holds. (The reference-aware `delete_selection`
    /// variant is exercised by the operations fixture; here we use the panel
    /// delete which is the production surface for delete_at.)
    #[test]
    fn production_route_delete_selection_journals_through_op_apply() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
            ("B".into(), Visibility::Preview, false),
            ("C".into(), Visibility::Preview, false),
        ]);
        // Select an element on the canvas so doc.delete_selection has an operand.
        // delete_clean_confirm_ok is the reference-aware delete OK path:
        // snapshot + doc.delete_selection. Build the selection directly.
        {
            use crate::document::document::ElementSelection;
            let mut d = st.tabs[st.active_tab].model.document().clone();
            d.selection = vec![ElementSelection::all(vec![1])];
            st.tabs[st.active_tab].model.set_document_for_test(d);
        }
        let pre_doc = st.tabs[st.active_tab].model.document().clone();
        let before = st.tabs[st.active_tab].model.journal().len();

        // Drive the production doc.delete_selection handler (the reference-aware
        // delete OK path), which now routes through op_apply.
        let eval_ctx = serde_json::json!({});
        let effects = vec![
            serde_json::json!("snapshot"),
            serde_json::json!({"doc.delete_selection": null}),
        ];
        run_yaml_effects_named(&effects, &eval_ctx, &mut st, Some("delete_clean_confirm_ok"));

        let model = &st.tabs[st.active_tab].model;
        assert_eq!(model.journal().len(), before + 1,
            "delete_selection commits one transaction");
        let txn = model.journal().last().expect("a committed transaction");
        assert_eq!(txn.ops.len(), 1, "exactly one delete_selection op journaled");
        assert_eq!(txn.ops[0].op, "delete_selection", "the journaled verb");
        // The live doc dropped layer B.
        let layers = &model.document().layers;
        assert_eq!(layers.len(), 2);
        assert_eq!(tab_layer(&st, 0).name(), "A");
        assert_eq!(tab_layer(&st, 1).name(), "C");
        // checkpoint_equivalence.
        assert_artboard_checkpoint_equivalence(&st, pre_doc);
    }

    /// OP_LOG.md §9 — the NATIVE no-orphan Delete/Cut gesture (`menu_bar.rs` +
    /// `keyboard.rs` fast path) routes through `op_apply` via the shared
    /// `journal_delete_selection` helper, so it journals a real
    /// `delete_selection` op (parity with the YAML orphan-confirm path and the
    /// sibling apps) while staying exactly one undo step. Drives the REAL helper
    /// the four production sites call.
    #[test]
    fn production_route_native_delete_selection_journals_through_op_apply() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
            ("B".into(), Visibility::Preview, false),
            ("C".into(), Visibility::Preview, false),
        ]);
        {
            use crate::document::document::ElementSelection;
            let mut d = st.tabs[st.active_tab].model.document().clone();
            d.selection = vec![ElementSelection::all(vec![1])];
            st.tabs[st.active_tab].model.set_document_for_test(d);
        }
        let pre_doc = st.tabs[st.active_tab].model.document().clone();
        let before = st.tabs[st.active_tab].model.journal().len();

        crate::document::op_apply::journal_delete_selection(
            &mut st.tabs[st.active_tab].model, "delete_selection");

        let model = &st.tabs[st.active_tab].model;
        assert_eq!(model.journal().len(), before + 1,
            "the native delete commits exactly one transaction");
        let txn = model.journal().last().expect("a committed transaction");
        assert_eq!(txn.ops.len(), 1, "exactly one delete_selection op journaled");
        assert_eq!(txn.ops[0].op, "delete_selection", "the journaled verb");
        assert_eq!(txn.name.as_deref(), Some("delete_selection"),
            "the txn is named with the gesture verb");
        // The live doc dropped layer B.
        let layers = &model.document().layers;
        assert_eq!(layers.len(), 2);
        assert_eq!(tab_layer(&st, 0).name(), "A");
        assert_eq!(tab_layer(&st, 1).name(), "C");
        // checkpoint_equivalence: replay == snapshot path, byte-identical.
        assert_artboard_checkpoint_equivalence(&st, pre_doc);
        // One undo step restores the deletion (one gesture = one undo step).
        st.tabs[st.active_tab].model.undo();
        assert_eq!(st.tabs[st.active_tab].model.document().layers.len(), 3,
            "a single undo restores all three layers");
    }

    // OP_LOG.md §9 Phase P5 — production-route proofs for the THREE group/layer
    // wrapping verbs. These drive the REAL renderer.rs production handler
    // (`dispatch_action` → the composite action) against a real AppState/Model and
    // assert (per verb): (1) exactly ONE op journaled with the RESOLVED flat params
    // (plain `[[..],..]` paths; wrap_in_layer carrying the LITERAL resolved name —
    // NOT the next_layer_name expr); (2) the live tree mutated correctly via the
    // multi-step reconstruction; (3) targets; (4) checkpoint_equivalence — the
    // journal replays byte-identically to the snapshot path, proving the multi-step
    // reconstructs the EXACT tree (child order + insertion index) from the op alone.

    /// `new_group` drives `doc.wrap_in_group` over the panel selection. Journals
    /// exactly ONE `wrap_in_group` op carrying the RESOLVED plain index arrays; the
    /// live tree gets a new Group at the topmost source index wrapping both
    /// selections in document order.
    #[test]
    fn production_route_new_group_journals_one_wrap_in_group() {
        use crate::geometry::element::Element;
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
            ("B".into(), Visibility::Preview, false),
            ("C".into(), Visibility::Preview, false),
        ]);
        // Select top-level layers 0 and 2 (paths [0] and [2]).
        st.panel_selections_mut().unwrap().layers = vec![vec![0], vec![2]];
        let pre_doc = st.tabs[st.active_tab].model.document().clone();
        let before = st.tabs[st.active_tab].model.journal().len();

        let params = serde_json::Map::new();
        dispatch_action("new_group", &params, &mut st);

        let model = &st.tabs[st.active_tab].model;
        // (1) exactly one named transaction journaling exactly ONE wrap_in_group op
        // carrying the RESOLVED plain index arrays.
        assert_eq!(model.journal().len(), before + 1,
            "new_group commits one transaction");
        let txn = model.journal().last().expect("a committed transaction");
        assert_eq!(txn.name.as_deref(), Some("new_group"));
        assert_eq!(txn.ops.len(), 1,
            "exactly ONE op journaled (the multi-step wrap is ONE op)");
        let op = &txn.ops[0];
        assert_eq!(op.op, "wrap_in_group", "the journaled verb is wrap_in_group");
        assert_eq!(op.params["paths"], serde_json::json!([[0], [2]]),
            "the op carries the RESOLVED plain index arrays (sorted document order)");
        // (2) the live doc: new Group at idx 0 (topmost source) wrapping A + C; B
        // survives at idx 1.
        let layers = &model.document().layers;
        assert_eq!(layers.len(), 2);
        match &layers[0] {
            Element::Group(g) => {
                assert_eq!(g.children.len(), 2, "the group wraps both selections");
                assert_eq!(g.children[0].common().name.as_deref(), Some("A"));
                assert_eq!(g.children[1].common().name.as_deref(), Some("C"));
            }
            other => panic!("expected Group at idx 0, got {other:?}"),
        }
        assert_eq!(tab_layer(&st, 1).name(), "B");
        // (3) targets: A and C are id-less, no container id assigned ⇒ empty.
        assert!(op.targets.is_empty(),
            "id-less wrapped elements + no assigned id ⇒ empty targets");
        // (4) checkpoint_equivalence.
        assert_artboard_checkpoint_equivalence(&st, pre_doc);
    }

    /// `collect_in_new_layer` drives `doc.wrap_in_layer` with
    /// `name: active_document.next_layer_name`. The CRITICAL P5 proof: the renderer
    /// evaluates `next_layer_name` against the LIVE doc FIRST and journals the
    /// RESOLVED LITERAL — NOT the expr. The setup is rigged so re-deriving the name
    /// on replay (from the mutated tree) would yield a DIFFERENT name: with two
    /// existing layers "Layer 1"/"Layer 2", `next_layer_name` resolves to "Layer 3";
    /// after both are wrapped, the only surviving layer is the new "Layer 3", so a
    /// re-derivation would pick "Layer 1". Pinning the journaled literal to "Layer 3"
    /// + the checkpoint_equivalence gate together prove replay reuses the literal.
    #[test]
    fn production_route_collect_in_new_layer_journals_resolved_name_literal() {
        use crate::geometry::element::Element;
        let mut st = make_state_with_layers(vec![
            ("Layer 1".into(), Visibility::Preview, false),
            ("Layer 2".into(), Visibility::Preview, false),
        ]);
        // Compute the name the renderer SHOULD resolve, BEFORE the mutation, the
        // same way the eval ctx derives it (smallest "Layer N" not already taken).
        let resolved_name_before = {
            let existing: std::collections::HashSet<String> = st.tabs[st.active_tab]
                .model.document().layers.iter()
                .filter_map(|e| match e {
                    Element::Layer(le) => Some(le.name().to_string()),
                    _ => None,
                })
                .collect();
            let mut n = 1usize;
            loop {
                let cand = format!("Layer {n}");
                if !existing.contains(&cand) { break cand; }
                n += 1;
            }
        };
        assert_eq!(resolved_name_before, "Layer 3",
            "with Layer 1 + Layer 2 present, next_layer_name resolves to Layer 3");

        st.panel_selections_mut().unwrap().layers = vec![vec![0], vec![1]];
        let pre_doc = st.tabs[st.active_tab].model.document().clone();
        let before = st.tabs[st.active_tab].model.journal().len();

        let params = serde_json::Map::new();
        dispatch_action("collect_in_new_layer", &params, &mut st);

        let model = &st.tabs[st.active_tab].model;
        // (1) exactly one wrap_in_layer op.
        assert_eq!(model.journal().len(), before + 1,
            "collect_in_new_layer commits one transaction");
        let txn = model.journal().last().expect("a committed transaction");
        assert_eq!(txn.name.as_deref(), Some("collect_in_new_layer"));
        assert_eq!(txn.ops.len(), 1, "exactly ONE wrap_in_layer op journaled");
        let op = &txn.ops[0];
        assert_eq!(op.op, "wrap_in_layer");
        assert_eq!(op.params["paths"], serde_json::json!([[0], [1]]),
            "the op carries the RESOLVED plain index arrays");
        // THE P5 CRUX: the op carries the RESOLVED name LITERAL — equal to what
        // next_layer_name returned BEFORE the mutation ("Layer 3"), NOT the expr
        // string "active_document.next_layer_name".
        assert_eq!(op.params["name"], serde_json::json!(resolved_name_before),
            "wrap_in_layer journals the RESOLVED name literal, not the expr");
        assert_eq!(op.params["name"], serde_json::json!("Layer 3"));
        assert_ne!(op.params["name"], serde_json::json!("active_document.next_layer_name"),
            "the op must NOT carry the name expr (replay has no eval context)");
        // (2) the live doc: both originals collected into ONE new top-level layer.
        let layers = &model.document().layers;
        assert_eq!(layers.len(), 1, "both layers collected into one new layer");
        match &layers[0] {
            Element::Layer(le) => {
                assert_eq!(le.name(), "Layer 3", "the new layer carries the resolved name");
                assert_eq!(le.children.len(), 2, "it wraps both collected layers");
            }
            other => panic!("expected Layer at idx 0, got {other:?}"),
        }
        // (3) targets: id-less collected layers + no assigned id ⇒ empty.
        assert!(op.targets.is_empty());
        // (4) checkpoint_equivalence: replay reuses the LITERAL "Layer 3" (a
        // re-derivation would have produced "Layer 1" — the gate would catch it).
        assert_artboard_checkpoint_equivalence(&st, pre_doc);
    }

    /// `flatten_artwork` drives `doc.unpack_group_at` per panel-selected path.
    /// Journals exactly ONE `unpack_group_at` op (single selection) carrying the
    /// RESOLVED plain index path; the live tree replaces the group with its
    /// children at the vacated position, ascending. Children keep their identities.
    #[test]
    fn production_route_flatten_artwork_journals_one_unpack_group_at() {
        use crate::geometry::element::{Element, GroupElem, LayerElem, CommonProps};
        use std::rc::Rc;
        let mut st = make_state_with_layers(vec![
            ("Layer 1".into(), Visibility::Preview, false),
        ]);
        // Build [Layer A, Group(c1, c2), Layer B] at the top level.
        let mk_layer = |name: &str| Element::Layer(LayerElem {
            children: Vec::new(), isolated_blending: false, knockout_group: false,
            common: CommonProps { name: Some(name.into()), ..Default::default() },
            color: None,
        });
        let group = Element::Group(GroupElem {
            children: vec![Rc::new(mk_layer("c1")), Rc::new(mk_layer("c2"))],
            isolated_blending: false, knockout_group: false,
            common: CommonProps::default(),
        });
        {
            let mut new_doc = st.tabs[st.active_tab].model.document().clone();
            new_doc.layers = vec![mk_layer("A"), group, mk_layer("B")];
            st.tabs[st.active_tab].model.set_document_for_test(new_doc);
        }
        // Select the group (path [1]).
        st.panel_selections_mut().unwrap().layers = vec![vec![1]];
        let pre_doc = st.tabs[st.active_tab].model.document().clone();
        let before = st.tabs[st.active_tab].model.journal().len();

        let params = serde_json::Map::new();
        dispatch_action("flatten_artwork", &params, &mut st);

        let model = &st.tabs[st.active_tab].model;
        // (1) exactly one unpack_group_at op carrying the RESOLVED plain path.
        assert_eq!(model.journal().len(), before + 1,
            "flatten_artwork commits one transaction");
        let txn = model.journal().last().expect("a committed transaction");
        assert_eq!(txn.name.as_deref(), Some("flatten_artwork"));
        assert_eq!(txn.ops.len(), 1, "exactly ONE unpack_group_at op journaled");
        let op = &txn.ops[0];
        assert_eq!(op.op, "unpack_group_at");
        assert_eq!(op.params["path"], serde_json::json!([1]),
            "the op carries the RESOLVED plain index path");
        // (2) the live doc: group dissolved into c1, c2 at the vacated position.
        let names: Vec<String> = model.document().layers.iter().map(|e| match e {
            Element::Layer(le) => le.name().to_string(),
            other => format!("{other:?}"),
        }).collect();
        assert_eq!(names, vec!["A", "c1", "c2", "B"]);
        // (3) targets: the unpacked children are id-less ⇒ empty.
        assert!(op.targets.is_empty());
        // (4) checkpoint_equivalence.
        assert_artboard_checkpoint_equivalence(&st, pre_doc);
    }

    // ── Phase 3 Group B: doc.delete_at / doc.clone_at / doc.insert_after

    #[test]
    fn doc_delete_at_top_level() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
            ("B".into(), Visibility::Preview, false),
            ("C".into(), Visibility::Preview, false),
        ]);
        let eval_ctx = serde_json::json!({});
        // Mirror real actions: a doc.* mutation rides a `snapshot` txn.
        let effects = vec![
            serde_json::json!("snapshot"),
            serde_json::json!({"doc.delete_at": "path(1)"}),
        ];
        run_yaml_effects(&effects, &eval_ctx, &mut st);
        let layers = &st.tabs[st.active_tab].model.document().layers;
        assert_eq!(layers.len(), 2);
        assert_eq!(tab_layer(&st, 0).name(), "A");
        assert_eq!(tab_layer(&st, 1).name(), "C");
    }

    #[test]
    fn doc_clone_at_then_insert_after_duplicates() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
            ("B".into(), Visibility::Preview, false),
        ]);
        let eval_ctx = serde_json::json!({});
        let effects = vec![
            serde_json::json!("snapshot"),
            serde_json::json!({"doc.clone_at": "path(0)", "as": "clone"}),
            serde_json::json!({"doc.insert_after": {"path": "path(0)", "element": "clone"}}),
        ];
        run_yaml_effects(&effects, &eval_ctx, &mut st);
        let layers = &st.tabs[st.active_tab].model.document().layers;
        assert_eq!(layers.len(), 3);
        assert_eq!(tab_layer(&st, 0).name(), "A");
        assert_eq!(tab_layer(&st, 1).name(), "A");   // clone
        assert_eq!(tab_layer(&st, 2).name(), "B");
    }

    /// THE PRESERVATION LAW at `doc.clone_at` — the binder behind the Layers
    /// panel's Duplicate (workspace/actions.yaml `duplicate_layer_selection`).
    /// `clone_element_at` returned `get_element(...).cloned()` VERBATIM, id
    /// included, and `doc.insert_after` put it in the same parent while the
    /// original stayed, so duplicating an identified layer left TWO live
    /// elements wearing each id — at every depth, since the clone is deep.
    /// That breaks REFERENCE_GRAPH.md §2.5's uniqueness invariant and opens
    /// the silent-rebinding hazard of EDIT_SEMANTICS_FREEZE.md §3.7.
    ///
    /// A COPY IS BORN ID-LESS — `Controller::copy_selection`'s landed rule,
    /// applied here through the same `clear_ids` helper. The value-in-op
    /// contract is unaffected: the op still carries the WHOLE element as
    /// literal JSON, so replay inserts byte-identically — the bytes simply no
    /// longer carry a stolen id.
    #[test]
    fn doc_clone_at_does_not_duplicate_ids() {
        use crate::geometry::element::{
            CommonProps, Element, LayerElem, RectElem,
        };
        use std::rc::Rc;
        fn ids_with_repeats(e: &Element, out: &mut Vec<String>) {
            if let Some(id) = e.common().id.as_ref() {
                out.push(id.clone());
            }
            if let Some(children) = e.children() {
                for c in children { ids_with_repeats(c, out); }
            }
        }
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
        ]);
        // Give layer 0 an id AND an identified child, so the walk has to
        // descend past the cloned element itself.
        {
            let mut doc = st.tabs[st.active_tab].model.document().clone();
            let Element::Layer(le) = &mut doc.layers[0] else { panic!("layer") };
            le.common.id = Some("lyr-1".to_string());
            le.children.push(Rc::new(Element::Rect(RectElem {
                x: 3.0, y: 4.0, width: 20.0, height: 10.0, rx: 0.0, ry: 0.0,
                fill: None, stroke: None,
                common: CommonProps {
                    id: Some("kid-1".to_string()),
                    name: Some("hull".to_string()),
                    ..Default::default()
                },
                fill_gradient: None, stroke_gradient: None,
            })));
            st.tabs[st.active_tab].model.set_document_for_test(doc);
        }
        let eval_ctx = serde_json::json!({});
        let effects = vec![
            serde_json::json!("snapshot"),
            serde_json::json!({"doc.clone_at": "path(0)", "as": "clone"}),
            serde_json::json!({"doc.insert_after": {"path": "path(0)", "element": "clone"}}),
        ];
        run_yaml_effects(&effects, &eval_ctx, &mut st);
        let layers = st.tabs[st.active_tab].model.document().layers.clone();
        assert_eq!(layers.len(), 2, "the duplicate landed");
        // MANDATORY GEOMETRY PAIRING: the clone really carries the child's
        // geometry, so this is a real duplicate and not an empty shell.
        let Element::Layer(copy) = &layers[1] else { panic!("layer") };
        let Element::Rect(r) = copy.children[0].as_ref() else { panic!("rect") };
        assert!((r.x - 3.0).abs() < 1e-9 && (r.y - 4.0).abs() < 1e-9
                && (r.width - 20.0).abs() < 1e-9,
                "the clone carries the source child's geometry, got {},{} {}x{}",
                r.x, r.y, r.width, r.height);
        assert_eq!(r.common.name.as_deref(), Some("hull"),
                   "everything but identity copies");
        // The COPY is born id-less, at every depth.
        assert!(copy.common.id.is_none(),
                "the clone wears {:?} — still live on the original",
                copy.common.id);
        assert!(r.common.id.is_none(),
                "a NESTED id rode out on the clone: {:?}", r.common.id);
        // The ORIGINAL is a bystander (T4): untouched, ids included.
        let Element::Layer(src) = &layers[0] else { panic!("layer") };
        assert_eq!(src.common.id.as_deref(), Some("lyr-1"));
        assert_eq!(src.children[0].common().id.as_deref(), Some("kid-1"));
        // And the document invariant, stated directly.
        let mut seen = Vec::new();
        for l in &layers { ids_with_repeats(l, &mut seen); }
        let mut sorted = seen.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), seen.len(),
                   "clone_at left a duplicate id in the document: {seen:?}");
    }

    /// Row 318: every leaf kind the spec names by its summary
    /// (`foreach::LEAF_NAME_KINDS`) is drawn by a renderer that asks
    /// `leaf_ax_label`, so the label sits on the web's own control. The kind's
    /// renderer is read from `render_el_settled`'s dispatch (the default arm,
    /// `render_placeholder`, for a kind it does not list). PENDING (empty since
    /// row 318c) is held EXACT, so a renderer that gains the call without
    /// leaving it reds as surely as one that loses it.
    #[test]
    fn every_summary_named_leaf_renderer_asks_leaf_ax_label() {
        const PENDING: &[&str] = &[];
        let src = include_str!("renderer.rs");
        let dispatch = src.split("fn render_el_settled(").nth(1).expect("the dispatch")
            .split("_ => render_placeholder").next().expect("its default arm");
        let renderer_of = |kind: &str| -> String {
            dispatch.lines().find_map(|l| {
                let (lhs, rhs) = l.split_once("=>")?;
                lhs.split('|').any(|k| k.trim() == format!("\"{kind}\""))
                    .then(|| rhs.trim().split('(').next().unwrap_or("").to_string())
            }).unwrap_or_else(|| "render_placeholder".to_string())
        };
        let body_of = |f: &str| -> &str {
            let start = src.find(&format!("\nfn {f}(")).unwrap_or_else(|| panic!("no fn {f}"));
            let rest = &src[start + 1..];
            // A top-level fn ends at its closing brace in column 0; the next
            // `fn` is not the boundary (the last renderer is followed by the
            // test module, which names `leaf_ax_label(` itself).
            &rest[..rest.find("\n}\n").map_or(rest.len(), |i| i + 2)]
        };
        let mut lacking: Vec<&str> = crate::interpreter::foreach::LEAF_NAME_KINDS.iter()
            .filter(|(_, takes)| *takes)
            .map(|(k, _)| *k)
            .filter(|k| !body_of(&renderer_of(k)).contains("leaf_ax_label("))
            .collect();
        lacking.sort();
        assert!(renderer_of("number_input") == "render_number_input" && renderer_of("placeholder") == "render_placeholder",
                "control: the dispatch reads");
        assert_eq!(lacking, PENDING, "summary-named leaf kinds whose renderer does not ask leaf_ax_label");
    }

    /// Row 332: the web hides a leaf from a screen reader exactly when the
    /// fixture marks its kind `decoration` (`foreach::DECORATION_KINDS`). Each
    /// decoration kind's renderer, read from `render_el_settled`'s dispatch,
    /// asks `decoration_hidden` with its OWN kind; no other leaf kind's renderer
    /// asks it at all; and the helper answers `Some("true")` for exactly the
    /// decoration kinds. A table and a renderer that disagree red by kind.
    /// Row 335: the same renderer marks the node `data-decoration` by its own
    /// kind (`decoration_mark`), the population GUIEYES
    /// `decoration_kinds_hidden` reads live, so the marker and the attribute it
    /// checks come from one site, and a renderer that drops one reds here.
    #[test]
    fn the_web_hides_exactly_the_decoration_kinds() {
        use crate::interpreter::foreach::{DECORATION_KINDS, LEAF_NAME_KINDS};
        let src = include_str!("renderer.rs");
        let dispatch = src.split("fn render_el_settled(").nth(1).expect("the dispatch")
            .split("_ => render_placeholder").next().expect("its default arm");
        let renderer_of = |kind: &str| -> String {
            dispatch.lines().find_map(|l| {
                let (lhs, rhs) = l.split_once("=>")?;
                lhs.split('|').any(|k| k.trim() == format!("\"{kind}\""))
                    .then(|| rhs.trim().split('(').next().unwrap_or("").to_string())
            }).unwrap_or_else(|| "render_placeholder".to_string())
        };
        let body_of = |f: &str| -> &str {
            let start = src.find(&format!("\nfn {f}(")).unwrap_or_else(|| panic!("no fn {f}"));
            let rest = &src[start + 1..];
            &rest[..rest.find("\n}\n").map_or(rest.len(), |i| i + 2)]
        };
        assert!(renderer_of("icon") == "render_icon" && renderer_of("separator") == "render_separator"
                && renderer_of("spacer") == "render_spacer", "control: the dispatch reads");
        let mut wrong: Vec<String> = Vec::new();
        for (kind, _) in LEAF_NAME_KINDS {
            let body = body_of(&renderer_of(kind));
            let deco = DECORATION_KINDS.contains(kind);
            if deco != body.contains(&format!("decoration_hidden(\"{kind}\")")) {
                wrong.push(format!("{kind}: renderer"));
            }
            if !deco && body.contains("decoration_hidden(") {
                wrong.push(format!("{kind}: asks for another kind"));
            }
            if deco != (super::decoration_hidden(kind) == Some("true")) {
                wrong.push(format!("{kind}: helper"));
            }
            if deco != body.contains(&format!("decoration_mark(\"{kind}\")")) {
                wrong.push(format!("{kind}: marker"));
            }
            if !deco && body.contains("decoration_mark(") {
                wrong.push(format!("{kind}: marks another kind"));
            }
            if super::decoration_mark(kind) != (deco.then_some(*kind)) {
                wrong.push(format!("{kind}: marker helper"));
            }
        }
        assert_eq!(wrong, Vec::<String>::new(), "leaf kinds the web hides other than as the fixture's `decoration` column says");
    }

    #[test]
    fn delete_layer_selection_action_via_yaml() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
            ("B".into(), Visibility::Preview, false),
            ("C".into(), Visibility::Preview, false),
        ]);
        st.panel_selections_mut().unwrap().layers = vec![vec![0], vec![2]];
        let params = serde_json::Map::new();
        dispatch_action("delete_layer_selection", &params, &mut st);
        let layers = &st.tabs[st.active_tab].model.document().layers;
        assert_eq!(layers.len(), 1);
        assert_eq!(tab_layer(&st, 0).name(), "B");
        assert_eq!(st.layers_panel_selection().len(), 0);
    }

    /// Row 327: a transaction opened INSIDE a branch is named with its action.
    /// `delete_layer_selection` now holds its `snapshot` in an `if`'s `else`,
    /// and the transaction opens lazily there, so the nested batch owns and
    /// commits it. Until this row a nested batch was run with no action name,
    /// so that commit was anonymous (`name=None`): Swift's
    /// `productionRouteDeleteLayerSelectionJournalsDeleteAt` caught it, and this
    /// is its Rust twin. (The canvas `delete_selection` has had the same shape
    /// since 10-26; nothing pinned its name.)
    #[test]
    fn production_route_names_the_layers_delete_opened_inside_its_branch() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
            ("B".into(), Visibility::Preview, false),
            ("C".into(), Visibility::Preview, false),
        ]);
        st.panel_selections_mut().unwrap().layers = vec![vec![0], vec![2]];
        let before = st.tabs[st.active_tab].model.journal().len();
        dispatch_action("delete_layer_selection", &serde_json::Map::new(), &mut st);
        let model = &st.tabs[st.active_tab].model;
        assert_eq!(model.journal().len(), before + 1, "one transaction for the whole delete");
        let txn = model.journal().last().expect("a committed transaction");
        assert_eq!(txn.name.as_deref(), Some("delete_layer_selection"));
        assert_eq!(txn.ops.iter().map(|o| o.op.as_str()).collect::<Vec<_>>(), vec!["delete_at", "delete_at"]);
    }

    /// Row 327: a referenced rect, its live reference at [0,1], and the given
    /// Layers panel selection, in a one-tab web state.
    fn referenced_rect_state(panel_sel: Vec<Vec<usize>>) -> crate::workspace::app_state::AppState {
        use crate::document::test_fixture::{model_with, rect};
        let mut st = make_state_with_layers(vec![("A".into(), Visibility::Preview, false)]);
        let mut m = model_with(vec![rect(0.0, 0.0, 10.0, 10.0)], &[0]);
        crate::workspace::menu_native::make_instance(&mut m);
        crate::document::controller::Controller::set_selection(&mut m, vec![]);
        st.tabs[st.active_tab].model.set_document_for_test(m.document().clone());
        st.panel_selections_mut().unwrap().layers = panel_sel;
        st
    }

    /// Row 327: the Layers delete's question over the PANEL selection, which
    /// `delete_layer_selection` asks in its YAML (runtime_contexts.yaml).
    #[test]
    fn active_document_view_publishes_the_layers_panel_selection_orphan_count() {
        let read = |sel: Vec<Vec<usize>>| build_active_document_view(&referenced_rect_state(sel))
            ["layers_panel_selection_orphan_count"].clone();
        assert_eq!(read(vec![]), serde_json::json!(0), "nothing panel-selected");
        assert_eq!(read(vec![vec![0, 1]]), serde_json::json!(0), "the reference alone");
        assert_eq!(read(vec![vec![0, 0]]), serde_json::json!(1), "the referenced rect");
        assert_eq!(read(vec![vec![0, 0], vec![0, 1]]), serde_json::json!(0), "the target and its reference");
        let mut st = referenced_rect_state(vec![vec![0, 0]]);
        st.tabs.clear();
        assert_eq!(build_active_document_view(&st)["layers_panel_selection_orphan_count"], serde_json::json!(0),
                   "no tab");
    }

    /// Row 327: the web's Layers delete asks through the YAML. Until this row
    /// the ask was a native intercept in `dispatch_action_in_body`, and no
    /// test drove it with a referenced target.
    #[test]
    fn delete_layer_selection_asks_through_its_yaml_before_stranding_a_reference() {
        let mut st = referenced_rect_state(vec![vec![0, 0]]);
        let doc_json = |st: &crate::workspace::app_state::AppState|
            crate::geometry::test_json::document_to_test_json(st.tabs[st.active_tab].model.document());
        let before = doc_json(&st);
        let deferred = dispatch_action("delete_layer_selection", &serde_json::Map::new(), &mut st);
        let opened: Vec<_> = deferred.iter().filter_map(|e| e.get("open_dialog")).collect();
        assert_eq!(opened.len(), 1, "one dialog is asked for: {deferred:?}");
        assert_eq!(opened[0]["id"], "delete_layer_orphan_confirm");
        assert_eq!(opened[0]["params"]["count"], serde_json::json!(1), "it names the count");
        assert_eq!(doc_json(&st), before, "nothing is deleted yet");
        assert_eq!(st.layers_panel_selection(), &[vec![0, 0]], "the selection is kept for the confirm");

        let mut st = referenced_rect_state(vec![vec![0, 1]]);
        let deferred = dispatch_action("delete_layer_selection", &serde_json::Map::new(), &mut st);
        assert!(deferred.iter().all(|e| e.get("open_dialog").is_none()), "no orphan: no dialog {deferred:?}");
        assert_eq!(tab_layer(&st, 0).children.len(), 1, "the reference is deleted at once");
        assert!(st.layers_panel_selection().is_empty());
    }

    #[test]
    fn flatten_artwork_unpacks_panel_selected_groups() {
        use crate::geometry::element::{Element, GroupElem, LayerElem, CommonProps};
        use std::rc::Rc;
        let mut st = AppState::new();
        if st.tabs.is_empty() {
            use crate::workspace::app_state::TabState;
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        // Construct a doc: [Layer A, Group G(child1, child2), Layer B]
        let layer_a = Element::Layer(LayerElem { children: Vec::new(),
            isolated_blending: false, knockout_group: false,
            common: CommonProps { name: Some("A".into()), ..Default::default() },
            color: None,
        });
        let child1 = Element::Layer(LayerElem { children: Vec::new(),
            isolated_blending: false, knockout_group: false,
            common: CommonProps { name: Some("c1".into()), ..Default::default() },
            color: None,
        });
        let child2 = Element::Layer(LayerElem { children: Vec::new(),
            isolated_blending: false, knockout_group: false,
            common: CommonProps { name: Some("c2".into()), ..Default::default() },
            color: None,
        });
        let group = Element::Group(GroupElem {
            children: vec![Rc::new(child1), Rc::new(child2)],
            isolated_blending: false, knockout_group: false,
            common: CommonProps::default(),
        });
        let layer_b = Element::Layer(LayerElem { children: Vec::new(),
            isolated_blending: false, knockout_group: false,
            common: CommonProps { name: Some("B".into()), ..Default::default() },
            color: None,
        });
        let mut new_doc = st.tabs[st.active_tab].model.document().clone();
        new_doc.layers = vec![layer_a, group, layer_b];
        st.tabs[st.active_tab].model.set_document_for_test(new_doc);
        st.panel_selections_mut().unwrap().layers = vec![vec![1]];
        let params = serde_json::Map::new();
        dispatch_action("flatten_artwork", &params, &mut st);
        let layers = &st.tabs[st.active_tab].model.document().layers;
        assert_eq!(layers.len(), 4);
        // Children c1 and c2 are NOT Layers but are held as Rc<Element>;
        // the unpacker dereferences. After unpack: A, c1, c2, B.
        let names: Vec<String> = layers.iter().map(|e| match e {
            Element::Layer(le) => le.name().to_string(),
            _ => format!("{:?}", e),
        }).collect();
        assert_eq!(names, vec!["A", "c1", "c2", "B"]);
    }

    #[test]
    fn collect_in_new_layer_wraps_selection_at_end() {
        use crate::geometry::element::Element;
        let mut st = make_state_with_layers(vec![
            ("Layer 1".into(), Visibility::Preview, false),
            ("Layer 2".into(), Visibility::Preview, false),
            ("Layer 3".into(), Visibility::Preview, false),
        ]);
        st.panel_selections_mut().unwrap().layers = vec![vec![0], vec![2]];
        let params = serde_json::Map::new();
        dispatch_action("collect_in_new_layer", &params, &mut st);
        let layers = &st.tabs[st.active_tab].model.document().layers;
        assert_eq!(layers.len(), 2);
        // Layer 2 (not in selection) survives at idx 0;
        // new auto-named Layer 4 at idx 1 with Layer 1 + Layer 3 as children.
        assert_eq!(tab_layer(&st, 0).name(), "Layer 2");
        match &layers[1] {
            Element::Layer(le) => {
                assert_eq!(le.name(), "Layer 4");
                assert_eq!(le.children.len(), 2);
            }
            other => panic!("expected Layer at idx 1, got {:?}", other),
        }
    }

    #[test]
    fn new_group_action_wraps_top_level_layers() {
        // `dispatch_action` evaluates no `enabled_when` guard, so invoking
        // `new_group` directly still drives `doc.wrap_in_group` on top-level
        // layers (the Layers menu disables `new_group` for top-level
        // selections via `active_document.layers_panel_selection_groupable`).
        use crate::geometry::element::{Element, GroupElem};
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
            ("B".into(), Visibility::Preview, false),
            ("C".into(), Visibility::Preview, false),
        ]);
        st.panel_selections_mut().unwrap().layers = vec![vec![0], vec![2]];
        let params = serde_json::Map::new();
        dispatch_action("new_group", &params, &mut st);
        let layers = &st.tabs[st.active_tab].model.document().layers;
        assert_eq!(layers.len(), 2);
        // New Group at idx 0 (topmost source), B remains at idx 1
        match &layers[0] {
            Element::Group(g) => {
                assert_eq!(g.children.len(), 2);
            }
            other => panic!("expected Group at idx 0, got {:?}", other),
        }
        assert_eq!(tab_layer(&st, 1).name(), "B");
    }

    /// The breadcrumb's action keeps `level_index` levels: the first crumb
    /// (1) keeps the outermost, the chevron (0) exits, and a level at or
    /// above the depth pops nothing. It was a `log` stub, so the breadcrumb
    /// truncated the stack natively and this route never ran.
    #[test]
    fn exit_isolation_to_level_via_yaml_keeps_that_many_levels() {
        for (level, want) in [(1, vec![vec![0]]), (0, vec![]), (2, vec![vec![0], vec![0, 0]])] {
            let mut st = make_state_with_layers(vec![
                ("A".into(), Visibility::Preview, false),
            ]);
            *st.isolation_stack_mut().unwrap() = vec![vec![0], vec![0, 0]];
            let mut params = serde_json::Map::new();
            params.insert("level_index".into(), serde_json::json!(level));
            dispatch_action("exit_isolation_to_level", &params, &mut st);
            assert_eq!(st.isolation_stack(), &want[..], "level_index {level}");
        }
    }

    #[test]
    fn enter_isolation_mode_via_yaml_with_container_id() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
        ]);
        assert!(st.isolation_stack().is_empty());
        let mut params = serde_json::Map::new();
        params.insert("container_id".into(), serde_json::Value::String("0".into()));
        dispatch_action("enter_isolation_mode", &params, &mut st);
        assert_eq!(st.isolation_stack().len(), 1);
        assert_eq!(st.isolation_stack()[0], vec![0]);
    }

    /// Row 211: an isolation level must be a CONTAINER in the document. An
    /// empty `container_id` resolves to the root path and an out-of-range one
    /// to no element; both were pushed (the Mac app then trapped). Swift's twin
    /// is `enterIsolationModePushesOnlyAContainerPath`.
    #[test]
    fn enter_isolation_mode_pushes_only_a_container_path() {
        for bad in ["", "9", "0.5"] {
            let mut st = make_state_with_layers(vec![
                ("A".into(), Visibility::Preview, false),
                ("B".into(), Visibility::Preview, false),
            ]);
            let mut params = serde_json::Map::new();
            params.insert("container_id".into(), serde_json::Value::String(bad.into()));
            dispatch_action("enter_isolation_mode", &params, &mut st);
            assert!(st.isolation_stack().is_empty(), "container_id {bad:?} pushed {:?}", st.isolation_stack());
        }
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
            ("B".into(), Visibility::Preview, false),
        ]);
        let mut params = serde_json::Map::new();
        params.insert("container_id".into(), serde_json::Value::String("1".into()));
        dispatch_action("enter_isolation_mode", &params, &mut st);
        assert_eq!(st.isolation_stack(), &[vec![1]], "a real layer is pushed");
    }

    /// Isolation belongs to the DOCUMENT, so it lives on each tab's `Model`
    /// (route 4 slice 3b, fork 1; JasSwift already keeps it on `Model`):
    /// isolating a group in one tab does not isolate anything in another, and
    /// switching back finds it still isolated. Before, one stack on
    /// `AppState` served every tab.
    #[test]
    fn isolation_is_per_tab_and_does_not_leak_across_tabs() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
        ]);
        let mut params = serde_json::Map::new();
        params.insert("container_id".into(), serde_json::Value::String("0".into()));
        dispatch_action("enter_isolation_mode", &params, &mut st);
        assert_eq!(st.isolation_stack(), &[vec![0]]);
        st.tabs.push(crate::workspace::app_state::TabState::new());
        st.active_tab = 1;
        assert!(st.isolation_stack().is_empty(), "the second tab is not isolated");
        st.active_tab = 0;
        assert_eq!(st.isolation_stack(), &[vec![0]], "the first tab still is");
        assert_eq!(st.tabs[0].model.isolation_stack, vec![vec![0]]);
    }

    #[test]
    fn enter_isolation_mode_via_yaml_fallback_to_selection() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
            ("B".into(), Visibility::Preview, false),
        ]);
        st.panel_selections_mut().unwrap().layers = vec![vec![1]];
        let params = serde_json::Map::new();
        dispatch_action("enter_isolation_mode", &params, &mut st);
        assert_eq!(st.isolation_stack().len(), 1);
        assert_eq!(st.isolation_stack()[0], vec![1]);
    }

    #[test]
    fn new_layer_action_via_yaml_no_selection() {
        let mut st = make_state_with_layers(vec![
            ("Layer 1".into(), Visibility::Preview, false),
        ]);
        st.panel_selections_mut().unwrap().layers = vec![];
        let params = serde_json::Map::new();
        dispatch_action("new_layer", &params, &mut st);
        let layers = &st.tabs[st.active_tab].model.document().layers;
        assert_eq!(layers.len(), 2);
        // Auto-generated name skips Layer 1
        assert_eq!(tab_layer(&st, 1).name(), "Layer 2");
    }

    #[test]
    fn new_layer_action_via_yaml_with_selection_inserts_above() {
        let mut st = make_state_with_layers(vec![
            ("Layer 1".into(), Visibility::Preview, false),
            ("Layer 2".into(), Visibility::Preview, false),
            ("Layer 3".into(), Visibility::Preview, false),
        ]);
        st.panel_selections_mut().unwrap().layers = vec![vec![1]];
        let params = serde_json::Map::new();
        dispatch_action("new_layer", &params, &mut st);
        let layers = &st.tabs[st.active_tab].model.document().layers;
        assert_eq!(layers.len(), 4);
        // Inserted at index 2 (selection 1 + 1); next unused name is Layer 4
        assert_eq!(tab_layer(&st, 2).name(), "Layer 4");
        // Layer 3 shifted to index 3
        assert_eq!(tab_layer(&st, 3).name(), "Layer 3");
    }

    #[test]
    fn duplicate_layer_selection_action_via_yaml() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
            ("B".into(), Visibility::Preview, false),
        ]);
        st.panel_selections_mut().unwrap().layers = vec![vec![1]];
        let params = serde_json::Map::new();
        dispatch_action("duplicate_layer_selection", &params, &mut st);
        let layers = &st.tabs[st.active_tab].model.document().layers;
        assert_eq!(layers.len(), 3);
        assert_eq!(tab_layer(&st, 0).name(), "A");
        assert_eq!(tab_layer(&st, 1).name(), "B");
        assert_eq!(tab_layer(&st, 2).name(), "B");
    }

    #[test]
    fn open_layer_options_edit_mode_passes_layer_state() {
        let mut st = make_state_with_layers(vec![
            ("Target".into(), Visibility::Outline, true),
        ]);
        let mut params = serde_json::Map::new();
        params.insert("mode".into(), serde_json::Value::String("edit".into()));
        params.insert("layer_id".into(), serde_json::Value::String("0".into()));
        let deferred = dispatch_action("open_layer_options", &params, &mut st);
        // open_dialog is deferred with dialog params derived from the layer.
        let od = deferred.iter()
            .find_map(|e| e.get("open_dialog"))
            .and_then(|v| v.as_object())
            .expect("expected deferred open_dialog");
        let dlg_params = od.get("params").and_then(|p| p.as_object())
            .expect("open_dialog with params");
        assert_eq!(dlg_params.get("mode").and_then(|v| v.as_str()), Some("edit"));
        assert_eq!(dlg_params.get("layer_id").and_then(|v| v.as_str()), Some("0"));
        assert_eq!(dlg_params.get("name").and_then(|v| v.as_str()), Some("Target"));
        assert_eq!(dlg_params.get("lock").and_then(|v| v.as_bool()), Some(true));
        // visibility=outline → show=true (not invisible), preview=false
        assert_eq!(dlg_params.get("show").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(dlg_params.get("preview").and_then(|v| v.as_bool()), Some(false));
    }

    #[test]
    fn open_layer_options_create_mode_passes_defaults() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
        ]);
        let mut params = serde_json::Map::new();
        params.insert("mode".into(), serde_json::Value::String("create".into()));
        params.insert("layer_id".into(), serde_json::Value::Null);
        let deferred = dispatch_action("open_layer_options", &params, &mut st);
        let od = deferred.iter()
            .find_map(|e| e.get("open_dialog"))
            .and_then(|v| v.as_object())
            .expect("expected deferred open_dialog");
        let dlg_params = od.get("params").and_then(|p| p.as_object()).unwrap();
        // Create mode: layer_elem is null, so name defaults to empty,
        // lock to false, show/preview to true.
        assert_eq!(dlg_params.get("name").and_then(|v| v.as_str()), Some(""));
        assert_eq!(dlg_params.get("lock").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(dlg_params.get("show").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(dlg_params.get("preview").and_then(|v| v.as_bool()), Some(true));
    }

    #[test]
    fn layer_options_confirm_edit_mode_updates_layer() {
        let mut st = make_state_with_layers(vec![
            ("Old".into(), Visibility::Preview, false),
        ]);
        let mut params = serde_json::Map::new();
        params.insert("layer_id".into(), serde_json::Value::String("0".into()));
        params.insert("name".into(), serde_json::Value::String("Renamed".into()));
        params.insert("lock".into(), serde_json::Value::Bool(true));
        params.insert("show".into(), serde_json::Value::Bool(true));
        params.insert("preview".into(), serde_json::Value::Bool(false));
        let deferred = dispatch_action("layer_options_confirm", &params, &mut st);
        // Edit-mode YAML ends with close_dialog which is deferred.
        assert!(deferred.iter().any(|e| e.get("close_dialog").is_some()));
        let layer = tab_layer(&st, 0);
        assert_eq!(layer.name(), "Renamed");
        assert!(layer.common.locked);
        assert_eq!(layer.common.visibility, Visibility::Outline);
    }

    #[test]
    fn layer_options_confirm_show_off_sets_invisible() {
        // LYR-244: Show=false should set the layer's visibility to
        // Invisible regardless of preview.
        let mut st = make_state_with_layers(vec![
            ("L".into(), Visibility::Preview, false),
        ]);
        let mut params = serde_json::Map::new();
        params.insert("layer_id".into(), serde_json::Value::String("0".into()));
        params.insert("name".into(), serde_json::Value::String("L".into()));
        params.insert("lock".into(), serde_json::Value::Bool(false));
        params.insert("show".into(), serde_json::Value::Bool(false));
        params.insert("preview".into(), serde_json::Value::Bool(true));
        dispatch_action("layer_options_confirm", &params, &mut st);
        assert_eq!(
            tab_layer(&st, 0).common.visibility,
            Visibility::Invisible,
            "show=false should map to Invisible visibility",
        );
    }

    #[test]
    fn layer_options_confirm_create_mode_inserts_layer() {
        let mut st = make_state_with_layers(vec![
            ("Existing".into(), Visibility::Preview, false),
        ]);
        st.panel_selections_mut().unwrap().layers = vec![];
        let mut params = serde_json::Map::new();
        params.insert("layer_id".into(), serde_json::Value::Null);
        params.insert("name".into(), serde_json::Value::String("Brand New".into()));
        params.insert("lock".into(), serde_json::Value::Bool(false));
        params.insert("show".into(), serde_json::Value::Bool(true));
        params.insert("preview".into(), serde_json::Value::Bool(true));
        dispatch_action("layer_options_confirm", &params, &mut st);
        let layers = &st.tabs[st.active_tab].model.document().layers;
        assert_eq!(layers.len(), 2);
        assert_eq!(tab_layer(&st, 1).name(), "Brand New");
        assert_eq!(tab_layer(&st, 1).common.visibility, Visibility::Preview);
    }

    #[test]
    fn doc_delete_at_reverse_order_via_foreach() {
        let mut st = make_state_with_layers(vec![
            ("A".into(), Visibility::Preview, false),
            ("B".into(), Visibility::Preview, false),
            ("C".into(), Visibility::Preview, false),
            ("D".into(), Visibility::Preview, false),
        ]);
        let eval_ctx = serde_json::json!({});
        let effects = vec![
            serde_json::json!("snapshot"),
            serde_json::json!({
                "foreach": {"source": "[path(2), path(0)]", "as": "p"},
                "do": [{"doc.delete_at": "p"}]
            }),
        ];
        run_yaml_effects(&effects, &eval_ctx, &mut st);
        let layers = &st.tabs[st.active_tab].model.document().layers;
        assert_eq!(layers.len(), 2);
        assert_eq!(tab_layer(&st, 0).name(), "B");
        assert_eq!(tab_layer(&st, 1).name(), "D");
    }

    // ── Phase 4: Paragraph panel writes ─────────────────────────

    #[test]
    fn set_paragraph_field_radio_clears_others() {
        use crate::workspace::app_state::ParagraphPanelState;
        let mut pp = ParagraphPanelState::default();
        // Default has align_left=true. Click justify_center.
        set_paragraph_field(&mut pp, "justify_center", &serde_json::json!(true));
        assert!(!pp.align_left);
        assert!(pp.justify_center);
        assert!(!pp.align_center);
        assert!(!pp.justify_left);
    }

    #[test]
    fn set_paragraph_field_bullets_clears_numbered_list() {
        use crate::workspace::app_state::ParagraphPanelState;
        let mut pp = ParagraphPanelState::default();
        pp.numbered_list = "num-decimal".into();
        set_paragraph_field(&mut pp, "bullets", &serde_json::json!("bullet-disc"));
        assert_eq!(pp.bullets, "bullet-disc");
        assert_eq!(pp.numbered_list, "");
    }

    #[test]
    fn set_paragraph_field_numbered_clears_bullets() {
        use crate::workspace::app_state::ParagraphPanelState;
        let mut pp = ParagraphPanelState::default();
        pp.bullets = "bullet-disc".into();
        set_paragraph_field(&mut pp, "numbered_list", &serde_json::json!("num-decimal"));
        assert_eq!(pp.numbered_list, "num-decimal");
        assert_eq!(pp.bullets, "");
    }

    #[test]
    fn set_paragraph_field_empty_string_does_not_clear_other() {
        use crate::workspace::app_state::ParagraphPanelState;
        let mut pp = ParagraphPanelState::default();
        pp.numbered_list = "num-decimal".into();
        // Setting bullets to "" (the "None" option) shouldn't blow away
        // the user's chosen numbered_list value.
        set_paragraph_field(&mut pp, "bullets", &serde_json::json!(""));
        assert_eq!(pp.bullets, "");
        assert_eq!(pp.numbered_list, "num-decimal");
    }

    #[test]
    fn set_paragraph_field_indents_and_space() {
        use crate::workspace::app_state::ParagraphPanelState;
        let mut pp = ParagraphPanelState::default();
        set_paragraph_field(&mut pp, "left_indent", &serde_json::json!(18.0));
        set_paragraph_field(&mut pp, "right_indent", &serde_json::json!(9.0));
        set_paragraph_field(&mut pp, "first_line_indent", &serde_json::json!(-12.0));
        set_paragraph_field(&mut pp, "space_before", &serde_json::json!(6.0));
        set_paragraph_field(&mut pp, "space_after", &serde_json::json!(3.0));
        assert_eq!(pp.left_indent, 18.0);
        assert_eq!(pp.right_indent, 9.0);
        assert_eq!(pp.first_line_indent, -12.0);
        assert_eq!(pp.space_before, 6.0);
        assert_eq!(pp.space_after, 3.0);
    }

    fn select_first_text(st: &mut AppState) {
        use crate::workspace::app_state::TabState;
        use crate::document::document::ElementSelection;
        use crate::geometry::tspan::Tspan;
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        // Build an area-text element with one paragraph wrapper and
        // one body tspan. Start from empty_text_elem so the string
        // fields default sanely.
        let mut t = crate::tools::text_edit::empty_text_elem(0.0, 0.0, 200.0, 100.0);
        let wrapper = Tspan {
            id: 0, content: String::new(),
            jas_role: Some("paragraph".into()),
            ..Default::default()
        };
        let body = Tspan { id: 1, content: "hello".into(), ..Default::default() };
        t.tspans = vec![wrapper, body];
        let text_with_tspans = Element::Text(t);
        // Place the text inside the first layer.
        let mut new_doc = st.tabs[st.active_tab].model.document().clone();
        if let Some(Element::Layer(layer)) = new_doc.layers.get_mut(0) {
            layer.children = vec![std::rc::Rc::new(text_with_tspans)];
        }
        new_doc.selection = vec![ElementSelection::all(vec![0, 0])];
        st.tabs[st.active_tab].model.set_document_for_test(new_doc);
    }

    #[test]
    fn apply_paragraph_panel_writes_indents_to_wrapper() {
        let mut st = AppState::new();
        select_first_text(&mut st);
        st.paragraph_panel.left_indent = 18.0;
        st.paragraph_panel.right_indent = 9.0;
        st.apply_paragraph_panel_to_selection();
        let elem = st.tabs[st.active_tab].model.document().get_element(&vec![0usize, 0]).unwrap();
        if let crate::geometry::element::Element::Text(t) = elem {
            let w = &t.tspans[0];
            assert_eq!(w.jas_role.as_deref(), Some("paragraph"));
            assert_eq!(w.jas_left_indent, Some(18.0));
            assert_eq!(w.jas_right_indent, Some(9.0));
        } else {
            panic!("expected Text");
        }
    }

    #[test]
    fn apply_paragraph_panel_omits_defaults() {
        let mut st = AppState::new();
        select_first_text(&mut st);
        // Defaults (everything 0 / false / empty) should produce all
        // None on the wrapper — identity-value rule.
        st.apply_paragraph_panel_to_selection();
        let elem = st.tabs[st.active_tab].model.document().get_element(&vec![0usize, 0]).unwrap();
        if let crate::geometry::element::Element::Text(t) = elem {
            let w = &t.tspans[0];
            assert_eq!(w.jas_left_indent, None);
            assert_eq!(w.jas_right_indent, None);
            assert_eq!(w.jas_space_before, None);
            assert_eq!(w.jas_space_after, None);
            assert_eq!(w.jas_hyphenate, None);
            assert_eq!(w.jas_hanging_punctuation, None);
            assert_eq!(w.jas_list_style, None);
            assert_eq!(w.text_align, None);  // align_left (default) → omit
            assert_eq!(w.text_align_last, None);
        }
    }

    #[test]
    fn apply_paragraph_panel_alignment_radio() {
        let mut st = AppState::new();
        select_first_text(&mut st);
        // Set justify_center via setter (clears align_left).
        set_paragraph_field(&mut st.paragraph_panel, "justify_center", &serde_json::json!(true));
        st.apply_paragraph_panel_to_selection();
        let elem = st.tabs[st.active_tab].model.document().get_element(&vec![0usize, 0]).unwrap();
        if let crate::geometry::element::Element::Text(t) = elem {
            assert_eq!(t.tspans[0].text_align.as_deref(), Some("justify"));
            assert_eq!(t.tspans[0].text_align_last.as_deref(), Some("center"));
        }
    }

    #[test]
    fn reset_paragraph_panel_clears_wrapper_attrs() {
        let mut st = AppState::new();
        select_first_text(&mut st);
        // First populate wrapper with attrs.
        st.paragraph_panel.left_indent = 24.0;
        st.paragraph_panel.hyphenate = true;
        st.paragraph_panel.bullets = "bullet-disc".into();
        st.apply_paragraph_panel_to_selection();
        // Then reset.
        st.reset_paragraph_panel();
        let elem = st.tabs[st.active_tab].model.document().get_element(&vec![0usize, 0]).unwrap();
        if let crate::geometry::element::Element::Text(t) = elem {
            let w = &t.tspans[0];
            assert_eq!(w.jas_left_indent, None);
            assert_eq!(w.jas_hyphenate, None);
            assert_eq!(w.jas_list_style, None);
        }
        // Panel state itself reset to defaults.
        assert_eq!(st.paragraph_panel.left_indent, 0.0);
        assert!(!st.paragraph_panel.hyphenate);
        assert_eq!(st.paragraph_panel.bullets, "");
        assert!(st.paragraph_panel.align_left);  // back to default
    }

    fn select_first_rect(st: &mut AppState, fill_gradient: Option<crate::geometry::element::Gradient>) {
        use crate::workspace::app_state::TabState;
        use crate::document::document::ElementSelection;
        use crate::geometry::element::{
            CommonProps, Color, Fill, RectElem,
        };
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        let r = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 100.0, height: 50.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::rgb(1.0, 0.0, 0.0))),
            stroke: None,
            common: CommonProps::default(),
            fill_gradient: fill_gradient.map(Box::new),
            stroke_gradient: None,
        });
        let mut new_doc = st.tabs[st.active_tab].model.document().clone();
        if let Some(Element::Layer(layer)) = new_doc.layers.get_mut(0) {
            layer.children = vec![std::rc::Rc::new(r)];
        }
        new_doc.selection = vec![ElementSelection::all(vec![0, 0])];
        st.tabs[st.active_tab].model.set_document_for_test(new_doc);
    }

    /// The five input handlers whose per-panel writes were one block reach
    /// the selection through `commit_panel_field`, once each. The handlers are
    /// closures a native test cannot fire, so this reads their source: a
    /// handler that stops calling the host, or grows its own copy of the
    /// Character arm again, reds here. `text_input` and `toggle` keep their
    /// own blocks (their Stroke arms do not apply), and `length_input`'s
    /// nullable path keeps its Leading arm.
    #[test]
    fn value_handlers_write_panel_fields_through_one_host() {
        let src = include_str!("renderer.rs");
        // A top-level fn runs from its `fn` line to the first `}` in column 0.
        let body = |name: &str| -> &str {
            let head = format!("\nfn {name}(");
            assert_eq!(src.matches(&head).count(), 1, "fn {name} in renderer.rs");
            let start = src.find(&head).unwrap() + 1;
            let len = src[start..].find("\n}\n").expect("a closing brace in column 0");
            &src[start..start + len]
        };
        let host = "commit_panel_field(";
        let arm = "Some(PanelKind::Character)";
        for (name, arms) in [("render_number_input", 0), ("render_length_input", 1),
                             ("render_select", 0), ("render_icon_select", 0),
                             ("render_combo_box", 0)] {
            let b = body(name);
            assert_eq!(b.matches(host).count(), 1, "{name} must call the host once");
            assert_eq!(b.matches(arm).count(), arms, "{name}: its own Character arms");
        }
        for name in ["render_text_input", "render_toggle"] {
            assert_eq!(body(name).matches(host).count(), 0, "{name}");
            assert_eq!(body(name).matches(arm).count(), 1, "{name}");
        }
    }

    /// **W2b-P (FB wave 2b, block §1.3).** `properties.yaml` says *"All
    /// fields are editable. Editing X/Y moves the selection."* A Properties
    /// value committed through the panel host reaches the selection, for each
    /// of the three kinds the panel binds: X is a `length_input`, opacity a
    /// `number_input`, blend a `select`. The web handlers dropped all three.
    #[test]
    fn properties_fields_commit_through_the_panel_host() {
        use crate::geometry::element::BlendMode;
        let mut st = AppState::new();
        select_first_rect(&mut st, None); // rect (0,0,100,50)
        let x = |st: &AppState| crate::canvas::render::selection_evaluated_bounds(
            st.tab().unwrap().model.document()).0;
        commit_panel_field(&mut st, Some(PanelKind::Properties), "prop_x", &serde_json::json!(40.0));
        assert!((x(&st) - 40.0).abs() < 1e-6, "X = 40 left the box at {}", x(&st));
        commit_panel_field(&mut st, Some(PanelKind::Properties), "prop_x", &serde_json::json!(70.0));
        assert!((x(&st) - 70.0).abs() < 1e-6, "X = 70 left the box at {}", x(&st));
        commit_panel_field(&mut st, Some(PanelKind::Properties), "prop_opacity", &serde_json::json!(40.0));
        commit_panel_field(&mut st, Some(PanelKind::Properties), "prop_blend", &serde_json::json!("multiply"));
        let doc = st.tab().unwrap().model.document();
        let e = doc.get_element(&vec![0, 0]).unwrap();
        assert!((e.opacity() - 0.4).abs() < 1e-6, "opacity {}", e.opacity());
        assert_eq!(e.mode(), BlendMode::Multiply);
    }

    /// An Opacity panel commit reaches the SELECTION, through the mapping the
    /// engine's panel door uses (`properties_host::opacity_prop_key`). The web
    /// arm was panel-local until 2026-11-06 (web level 2: the 2 opacity scripts).
    /// The panel's other keys reach no element, so a write to one changes nothing.
    #[test]
    fn opacity_fields_commit_to_the_selection() {
        use crate::geometry::element::BlendMode;
        let mut st = AppState::new();
        select_first_rect(&mut st, None);
        let before = st.tab().unwrap().model.document().get_element(&vec![0, 0]).unwrap().opacity();
        assert!((before - 1.0).abs() < 1e-6, "the fixture starts opaque, so the edit below is a change");
        commit_panel_field(&mut st, Some(PanelKind::Opacity), "opacity", &serde_json::json!(40.0));
        commit_panel_field(&mut st, Some(PanelKind::Opacity), "blend_mode", &serde_json::json!("multiply"));
        let doc = st.tab().unwrap().model.document();
        let e = doc.get_element(&vec![0, 0]).unwrap();
        assert!((e.opacity() - 0.4).abs() < 1e-6, "opacity PERCENT 40 reads 0.4 on the element: {}", e.opacity());
        assert_eq!(e.mode(), BlendMode::Multiply);
        let snapshot = crate::geometry::test_json::document_to_test_json(doc);
        commit_panel_field(&mut st, Some(PanelKind::Opacity), "thumbnails_hidden", &serde_json::json!(true));
        assert_eq!(crate::geometry::test_json::document_to_test_json(st.tab().unwrap().model.document()), snapshot,
                   "a panel-local key writes no element");
    }

    // ── Part B.2: Properties panel field editing ──────────────────────
    #[test]
    fn props_apply_x_moves() {
        let mut st = AppState::new();
        select_first_rect(&mut st, None); // rect (0,0,100,50)
        apply_properties_panel_field(&mut st, "prop_x", &serde_json::json!(40.0));
        let doc = st.tab().unwrap().model.document();
        assert!((crate::canvas::render::selection_evaluated_bounds(doc).0 - 40.0).abs() < 1e-6);
        // From a box that does not start at 0, so the move is the DIFFERENCE:
        // a host that moved by the typed value alone passed the first half.
        apply_properties_panel_field(&mut st, "prop_x", &serde_json::json!(70.0));
        let doc = st.tab().unwrap().model.document();
        assert!((crate::canvas::render::selection_evaluated_bounds(doc).0 - 70.0).abs() < 1e-6);
    }

    #[test]
    fn props_apply_w_scales() {
        let mut st = AppState::new();
        select_first_rect(&mut st, None);
        apply_properties_panel_field(&mut st, "prop_w", &serde_json::json!(200.0));
        let doc = st.tab().unwrap().model.document();
        let (_, _, w, h) = crate::canvas::render::selection_evaluated_bounds(doc);
        assert!((w - 200.0).abs() < 1e-6, "w={}", w);
        assert!((h - 50.0).abs() < 1e-6, "h={}", h);
    }

    #[test]
    fn props_w_with_constrain_scales_both() {
        let mut st = AppState::new();
        select_first_rect(&mut st, None); // 100x50
        st.properties_constrain = true;
        apply_properties_panel_field(&mut st, "prop_w", &serde_json::json!(200.0));
        let doc = st.tab().unwrap().model.document();
        let (_, _, w, h) = crate::canvas::render::selection_evaluated_bounds(doc);
        assert!((w - 200.0).abs() < 1e-6, "w={}", w);
        assert!((h - 100.0).abs() < 1e-6, "h={}", h); // H follows (×2)
    }

    #[test]
    fn props_apply_rotation_swaps_extents() {
        let mut st = AppState::new();
        select_first_rect(&mut st, None); // 100x50
        apply_properties_panel_field(&mut st, "prop_rotation", &serde_json::json!(90.0));
        let doc = st.tab().unwrap().model.document();
        let (_, _, w, h) = crate::canvas::render::selection_evaluated_bounds(doc);
        assert!((w - 50.0).abs() < 1e-4, "w={}", w);
        assert!((h - 100.0).abs() < 1e-4, "h={}", h);
    }

    #[test]
    fn props_apply_opacity_and_blend() {
        use crate::geometry::element::BlendMode;
        let mut st = AppState::new();
        select_first_rect(&mut st, None);
        apply_properties_panel_field(&mut st, "prop_opacity", &serde_json::json!(40.0));
        apply_properties_panel_field(&mut st, "prop_blend", &serde_json::json!("multiply"));
        let doc = st.tab().unwrap().model.document();
        let e = doc.get_element(&vec![0, 0]).unwrap();
        assert!((e.opacity() - 0.4).abs() < 1e-6);
        assert_eq!(e.mode(), BlendMode::Multiply);
    }

    #[test]
    fn props_w_multi_selection_scales_group() {
        use crate::document::document::ElementSelection;
        let mut st = AppState::new();
        select_first_rect(&mut st, None); // rect (0,0,100,50)
        // Add a second rect at x=200 and select both -> union bbox W = 300.
        {
            let mut nd = st.tabs[st.active_tab].model.document().clone();
            if let Some(Element::Layer(layer)) = nd.layers.get_mut(0) {
                layer.children.push(std::rc::Rc::new(Element::Rect(
                    crate::geometry::element::RectElem {
                        x: 200.0, y: 0.0, width: 100.0, height: 50.0, rx: 0.0, ry: 0.0,
                        fill: None, stroke: None,
                        common: crate::geometry::element::CommonProps::default(),
                        fill_gradient: None, stroke_gradient: None,
                    })));
            }
            nd.selection = vec![ElementSelection::all(vec![0, 0]),
                                ElementSelection::all(vec![0, 1])];
            st.tabs[st.active_tab].model.set_document_for_test(nd);
        }
        // Set W=600 -> group scales 2x about the bbox top-left (x only).
        apply_properties_panel_field(&mut st, "prop_w", &serde_json::json!(600.0));
        let (x, _, w, h) = crate::canvas::render::selection_evaluated_bounds(
            st.tab().unwrap().model.document());
        assert!((w - 600.0).abs() < 1e-6, "w={}", w);
        assert!((x - 0.0).abs() < 1e-6, "x={}", x);   // bbox top-left preserved
        assert!((h - 50.0).abs() < 1e-6, "h={}", h);  // H unchanged
    }

    // ── SHEAR-FIELD: shear apply (single / preserves-shear / multi) ────────
    /// Decompose a transform's shear angle (degrees) directly, mirroring the
    /// reference read-back: shear = atan((a*c + b*d) / (a*d - b*c)).
    fn decomposed_shear_deg(t: &crate::geometry::element::Transform) -> f64 {
        let det = t.a * t.d - t.b * t.c;
        ((t.a * t.c + t.b * t.d) / det).atan().to_degrees()
    }

    #[test]
    fn props_apply_shear() {
        // T2: rect 100x50 at origin, apply shear 30 -> decomposed shear ~= 30.
        let mut st = AppState::new();
        select_first_rect(&mut st, None); // rect (0,0,100,50)
        apply_properties_panel_field(&mut st, "prop_shear", &serde_json::json!(30.0));
        let doc = st.tab().unwrap().model.document();
        let e = doc.get_element(&vec![0, 0]).unwrap();
        let t = e.transform().expect("transform set by shear");
        assert!((decomposed_shear_deg(t) - 30.0).abs() < 1e-4,
            "shear={}", decomposed_shear_deg(t));
    }

    #[test]
    fn props_rotation_preserves_shear() {
        // T3: apply shear 30 THEN rotation 45 -> decomposed shear ~= 30 AND
        // rotation atan2(b,a) ~= 45 (the rotation upgrade keeps the shear).
        let mut st = AppState::new();
        select_first_rect(&mut st, None); // rect (0,0,100,50)
        apply_properties_panel_field(&mut st, "prop_shear", &serde_json::json!(30.0));
        apply_properties_panel_field(&mut st, "prop_rotation", &serde_json::json!(45.0));
        let doc = st.tab().unwrap().model.document();
        let e = doc.get_element(&vec![0, 0]).unwrap();
        let t = e.transform().expect("transform set");
        assert!((decomposed_shear_deg(t) - 30.0).abs() < 1e-4,
            "shear={}", decomposed_shear_deg(t));
        let rot = t.b.atan2(t.a).to_degrees();
        assert!((rot - 45.0).abs() < 1e-4, "rot={}", rot);
    }

    #[test]
    fn props_shear_multi_selection_shears_group() {
        // T4: two 10x10 rects at x=0 and x=100 (union (0,0,110,10), center
        // (55,5)); apply shear 45 -> evaluated bounds w~=120, h~=10, x~=-5.
        use crate::document::document::ElementSelection;
        let mut st = AppState::new();
        select_first_rect(&mut st, None); // we replace both children below
        {
            let mut nd = st.tabs[st.active_tab].model.document().clone();
            if let Some(Element::Layer(layer)) = nd.layers.get_mut(0) {
                let mk = |x: f64| std::rc::Rc::new(Element::Rect(
                    crate::geometry::element::RectElem {
                        x, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
                        fill: None, stroke: None,
                        common: crate::geometry::element::CommonProps::default(),
                        fill_gradient: None, stroke_gradient: None,
                    }));
                layer.children = vec![mk(0.0), mk(100.0)];
            }
            nd.selection = vec![ElementSelection::all(vec![0, 0]),
                                ElementSelection::all(vec![0, 1])];
            st.tabs[st.active_tab].model.set_document_for_test(nd);
        }
        apply_properties_panel_field(&mut st, "prop_shear", &serde_json::json!(45.0));
        let (x, _, w, h) = crate::canvas::render::selection_evaluated_bounds(
            st.tab().unwrap().model.document());
        assert!((w - 120.0).abs() < 1e-4, "w={}", w);
        assert!((h - 10.0).abs() < 1e-4, "h={}", h);
        assert!((x + 5.0).abs() < 1e-4, "x={}", x);
    }

    #[test]
    fn props_shear_no_selection_no_crash() {
        // Empty selection must be a no-op (mirrors the sibling guards).
        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(crate::workspace::app_state::TabState::new());
            st.active_tab = 0;
        }
        apply_properties_panel_field(&mut st, "prop_shear", &serde_json::json!(30.0));
    }

    #[test]
    fn sync_gradient_panel_uniform_with_gradient() {
        use crate::geometry::element::{
            Color, Gradient, GradientStop, GradientType, GradientMethod, StrokeSubMode,
        };
        let g = Gradient {
            gtype: GradientType::Radial,
            angle: 30.0,
            aspect_ratio: 200.0,
            method: GradientMethod::Smooth,
            dither: true,
            stroke_sub_mode: StrokeSubMode::Within,
            stops: vec![
                GradientStop { color: Color::rgb(0.0, 1.0, 0.0), opacity: 100.0, location: 0.0,   midpoint_to_next: 50.0 },
                GradientStop { color: Color::rgb(0.0, 0.0, 1.0), opacity: 100.0, location: 100.0, midpoint_to_next: 50.0 },
            ],
            nodes: Vec::new(),
            ..Gradient::default()
        };
        let mut st = AppState::new();
        st.fill_on_top = true;
        select_first_rect(&mut st, Some(g.clone()));
        st.sync_gradient_panel_from_selection();
        assert_eq!(st.gradient_panel.gtype, "radial");
        assert_eq!(st.gradient_panel.angle, 30.0);
        assert_eq!(st.gradient_panel.aspect_ratio, 200.0);
        assert_eq!(st.gradient_panel.method, "smooth");
        assert!(st.gradient_panel.dither);
        assert_eq!(st.gradient_panel.stops.len(), 2);
        assert!(!st.gradient_panel.preview_state);
    }

    #[test]
    fn sync_gradient_panel_solid_seeds_preview() {
        use crate::geometry::element::Color;
        let mut st = AppState::new();
        st.fill_on_top = true;
        // Selected element has a solid red fill, no gradient.
        select_first_rect(&mut st, None);
        st.sync_gradient_panel_from_selection();
        // Preview state set; first stop seeded from the solid color.
        assert!(st.gradient_panel.preview_state);
        assert_eq!(st.gradient_panel.gtype, "linear");
        assert_eq!(st.gradient_panel.stops.len(), 2);
        assert_eq!(st.gradient_panel.stops[0].color, Color::rgb(1.0, 0.0, 0.0));
        // Second stop is the conventional white per fill-type-coupling rule.
        assert_eq!(st.gradient_panel.stops[1].color, Color::WHITE);
    }

    /// The stop combos' `set:` on the web app: the panel's stops (synced
    /// from the selection) take the stop-edit law at the panel's selected
    /// index, the index follows the moved stop, and the panel is applied.
    /// A location crossing the right neighbour re-sorts (GRADIENT.md
    /// Combo-driven reorder); an opacity edit is a plain set.
    #[test]
    fn a_stop_combo_set_edits_the_selected_stop_and_applies_it() {
        use crate::geometry::element::{Color, Gradient, GradientStop};
        let stop = |c: Color, l: f64| GradientStop { color: c, opacity: 100.0, location: l, midpoint_to_next: 50.0 };
        let red = Color::rgb(1.0, 0.0, 0.0);
        let mut st = AppState::new();
        st.fill_on_top = true;
        select_first_rect(&mut st, Some(Gradient {
            stops: vec![stop(red, 0.0), stop(Color::BLACK, 50.0), stop(Color::WHITE, 100.0)],
            ..Gradient::default()
        }));
        st.sync_gradient_panel_from_selection();
        st.gradient_panel.selected_stop_index = 0;
        let set = |k: &str, v: serde_json::Value| {
            let mut m = serde_json::Map::new();
            m.insert(k.into(), v);
            m
        };
        apply_set_effects(&set("gradient_stop_location", serde_json::json!(70)), &mut st);
        let g = st.tabs[st.active_tab].model.document().get_element(&vec![0usize, 0]).unwrap()
            .fill_gradient().cloned().expect("fill_gradient should be set");
        let order: Vec<(Color, f64)> = g.stops.iter().map(|s| (s.color, s.location)).collect();
        assert_eq!(order, vec![(Color::BLACK, 50.0), (red, 70.0), (Color::WHITE, 100.0)]);
        assert_eq!(st.gradient_panel.selected_stop_index, 1, "the index follows the moved stop");
        apply_set_effects(&set("gradient_stop_opacity", serde_json::json!(25)), &mut st);
        let g = st.tabs[st.active_tab].model.document().get_element(&vec![0usize, 0]).unwrap()
            .fill_gradient().cloned().unwrap();
        assert_eq!(g.stops.iter().map(|s| s.opacity).collect::<Vec<_>>(), vec![100.0, 25.0, 100.0]);
    }

    #[test]
    fn the_sliders_whole_list_key_writes_the_selections_stops() {
        // WIDGET_EVENTS.md §The stops kind: a finished slider gesture sets
        // `gradient_stops` to the new list, which the selection takes whole.
        use crate::geometry::element::{Color, Gradient, GradientStop};
        let stop = |c: Color, loc: f64| GradientStop { color: c, opacity: 100.0, location: loc, midpoint_to_next: 40.0 };
        let mut st = AppState::new();
        st.fill_on_top = true;
        select_first_rect(&mut st, Some(Gradient {
            stops: vec![stop(Color::BLACK, 0.0), stop(Color::WHITE, 100.0)],
            ..Gradient::default()
        }));
        st.sync_gradient_panel_from_selection();
        let mut m = serde_json::Map::new();
        m.insert("gradient_stops".into(), serde_json::json!([
            {"color": "#000000", "opacity": 100, "location": 0, "midpoint_to_next": 50},
            {"color": "#ff0000", "opacity": 75, "location": 25, "midpoint_to_next": 50},
            {"color": "#ffffff", "opacity": 100, "location": 100, "midpoint_to_next": 40}]));
        apply_set_effects(&m, &mut st);
        let g = st.tabs[st.active_tab].model.document().get_element(&vec![0usize, 0]).unwrap()
            .fill_gradient().cloned().expect("fill_gradient should be set");
        assert_eq!(g.stops.iter().map(|s| (s.location, s.opacity, s.midpoint_to_next)).collect::<Vec<_>>(),
                   vec![(0.0, 100.0, 50.0), (25.0, 75.0, 50.0), (100.0, 100.0, 40.0)]);
        assert_eq!(g.stops[1].color, Color::rgb(1.0, 0.0, 0.0));
    }

    #[test]
    fn the_slider_pointer_reports_percent_along_the_box_and_dy_from_the_bar_centre() {
        // A 200 px slider at client (100, 50): its bar's centre line is y = 72.
        assert_eq!(slider_point(150.0, 72.0, 100.0, 50.0, 200.0), (25.0, 0.0));
        assert_eq!(slider_point(100.0, 93.0, 100.0, 50.0, 200.0), (0.0, 21.0));
        // Past either end the location is reported, not clamped (the law clamps).
        assert_eq!(slider_point(340.0, 50.0, 100.0, 50.0, 200.0), (120.0, -22.0));
        // An unmeasured box reports 0, never a division by zero.
        assert_eq!(slider_point(5.0, 22.0, 0.0, 0.0, 0.0), (0.0, 0.0));
    }

    #[test]
    fn a_midpoint_diamond_takes_a_press_in_the_band_above_the_bar() {
        // A 200 px slider, one diamond at 50 % (x = 100). The drawn diamond is
        // 10 px rotated; its target is the band above the bar, 14 px wide.
        let one = [50.0];
        let at = |x: f64, y: f64| slider_midpoint_at(x, y, 200.0, &one);
        // Off its middle row and off its centre: the drawn square misses these.
        assert_eq!((at(100.0, 7.0), at(103.0, 10.0), at(105.0, 1.0)), (Some(0), Some(0), Some(0)));
        // Half the target either side, and no further.
        assert_eq!((at(93.0, 7.0), at(107.0, 7.0)), (Some(0), Some(0)));
        assert_eq!((at(92.5, 7.0), at(107.5, 7.0)), (None, None));
        // The bar's rows are the bar's (an add), and above the widget is nothing.
        assert_eq!((at(100.0, 14.0), at(100.0, 22.0), at(100.0, -0.5)), (None, None, None));
        // An unmeasured box takes no press.
        assert_eq!(slider_midpoint_at(0.0, 7.0, 0.0, &one), None);
    }

    #[test]
    fn overlapping_diamond_targets_go_to_the_nearer_diamond_both_ways() {
        // Diamonds at 2.5 % and 7.5 % of 200 px: x = 5 and 15, 10 px apart.
        let two = [2.5, 7.5];
        let at = |x: f64| slider_midpoint_at(x, 7.0, 200.0, &two);
        assert_eq!((at(5.0), at(9.9), at(10.1), at(15.0)), (Some(0), Some(0), Some(1), Some(1)));
        // Equidistant: the first diamond, as on Windows (`MidpointAt`).
        assert_eq!(at(10.0), Some(0));
    }

    #[test]
    fn the_slider_keys_are_the_tables_and_nothing_else() {
        let named: Vec<_> = ["ArrowLeft", "ArrowRight", "Home", "End", "Delete", "Backspace"]
            .iter().map(|k| slider_key(k)).collect();
        assert_eq!(named, vec![Some("Left"), Some("Right"), Some("Home"), Some("End"),
                               Some("Delete"), Some("Backspace")]);
        assert_eq!(slider_key("ArrowUp"), None);
        assert_eq!(slider_key("q"), None);
    }

    #[test]
    fn a_web_slider_gesture_drags_the_panel_and_commits_the_document_once() {
        // WIDGET_EVENTS.md §The stops kind, in the web app: the panel struct
        // is the slider's store, a drag moves it and leaves the document, and
        // the release applies it to the selection once.
        use crate::geometry::element::{Color, Gradient, GradientStop};
        use serde_json::json;
        let stop = |c: Color, loc: f64| GradientStop { color: c, opacity: 100.0, location: loc, midpoint_to_next: 40.0 };
        let mut st = AppState::new();
        st.fill_on_top = true;
        select_first_rect(&mut st, Some(Gradient {
            stops: vec![stop(Color::BLACK, 0.0), stop(Color::WHITE, 100.0)],
            ..Gradient::default()
        }));
        st.sync_gradient_panel_from_selection();
        let doc = |st: &AppState| -> Vec<f64> {
            st.tabs[st.active_tab].model.document().get_element(&vec![0usize, 0]).unwrap()
                .fill_gradient().unwrap().stops.iter().map(|s| s.location).collect()
        };
        assert_eq!(st.gradient_slider_gesture("release", &json!({"location": 30, "dy": 0})), Err("NoPress"));
        assert_eq!(st.gradient_slider_gesture("press", &json!({"index": 0, "location": 0})), Ok(true));
        assert_eq!(st.gradient_slider_gesture("drag", &json!({"location": 30, "dy": 0})), Ok(true));
        assert_eq!(st.gradient_panel.stops[0].location, 30.0);
        assert_eq!(doc(&st), vec![0.0, 100.0], "a drag does not write the document");
        assert_eq!(st.gradient_slider_gesture("release", &json!({"location": 35, "dy": 0})), Ok(true));
        assert_eq!(doc(&st), vec![35.0, 100.0]);
        assert!(st.gradient_panel.press.is_null(), "the release clears the snapshot");
        // A key on the selected stop commits at once; an unknown key is inert.
        assert_eq!(st.gradient_slider_gesture("key", &json!({"key": "Right", "shift": true})), Ok(true));
        assert_eq!(doc(&st), vec![45.0, 100.0]);
        assert_eq!(st.gradient_slider_gesture("key", &json!({"key": "q"})), Ok(false));
    }

    /// Row 198, the web's half of a double click on a stop: `double_press`
    /// selects the stop (the midpoint goes to -1) and writes neither stops nor
    /// document, and the slider's shipped double_click behavior, resolved with
    /// event.value the stop's colour as the stop marker resolves it, is
    /// open_color_picker with target gradient_stop and that colour.
    #[test]
    fn a_web_double_click_on_a_stop_selects_it_and_resolves_the_picker_with_its_colour() {
        use crate::geometry::element::{Color, Gradient, GradientStop};
        use serde_json::json;
        let stop = |c: Color, loc: f64| GradientStop { color: c, opacity: 100.0, location: loc, midpoint_to_next: 40.0 };
        let mut st = AppState::new();
        st.fill_on_top = true;
        select_first_rect(&mut st, Some(Gradient {
            stops: vec![stop(Color::BLACK, 0.0), stop(Color::WHITE, 100.0)],
            ..Gradient::default()
        }));
        st.sync_gradient_panel_from_selection();
        st.gradient_panel.selected_midpoint_index = 0;
        let stops_of = |st: &AppState| st.tabs[st.active_tab].model.document().get_element(&vec![0usize, 0]).unwrap()
            .fill_gradient().unwrap().stops.clone();
        let before = stops_of(&st);
        assert_eq!(st.gradient_slider_gesture("double_press", &json!({"index": 1})), Ok(true));
        assert_eq!((st.gradient_panel.selected_stop_index, st.gradient_panel.selected_midpoint_index), (1, -1));
        assert_eq!(stops_of(&st), before, "a double press writes no stops");
        assert_eq!(st.gradient_slider_gesture("double_press", &json!({"index": 2})), Err("LawRefused"));
        fn by_id<'a>(n: &'a serde_json::Value, id: &str) -> Option<&'a serde_json::Value> {
            if n.get("id").and_then(|v| v.as_str()) == Some(id) {
                return Some(n);
            }
            match n {
                serde_json::Value::Object(m) => m.values().find_map(|v| by_id(v, id)),
                serde_json::Value::Array(a) => a.iter().find_map(|v| by_id(v, id)),
                _ => None,
            }
        }
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace");
        let slider = by_id(ws.panel("gradient_panel_content").unwrap(), "grad_slider").expect("the shipped slider");
        let ctx = json!({"event": {"value": "#ffffff"}, "panel": {}});
        let resolved = resolve_click_behaviors(slider, &ctx, "double_click");
        assert_eq!(resolved.len(), 1, "one double_click behavior");
        assert_eq!(resolved[0].0.as_deref(), Some("open_color_picker"));
        assert_eq!(resolved[0].1.get("target"), Some(&json!("gradient_stop")));
        assert_eq!(resolved[0].1.get("color"), Some(&json!("#ffffff")), "seeded with the stop's colour");
        assert!(resolve_click_behaviors(slider, &ctx, "click").is_empty(), "a single click runs nothing");
    }

    /// Row 198, step 4, the web's eyedropper press: with the pick armed, a press
    /// on a blue rect writes blue to stop 0 of the selected red rect's gradient
    /// and disarms; the selection is untouched. Unarmed, the same press is not
    /// the pick's (the tool would see it). The point is mapped through the
    /// tab's own view, as the canvas hands it over.
    #[test]
    fn a_web_eyedropper_press_writes_the_sampled_colour_to_the_selected_stop() {
        use crate::geometry::element::{Color, CommonProps, Fill, RectElem};
        let mut st = AppState::new();
        st.fill_on_top = true;
        select_first_rect(&mut st, None);
        let blue = Element::Rect(RectElem {
            x: 200.0, y: 0.0, width: 40.0, height: 40.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::rgb(0.0, 0.0, 1.0))), stroke: None,
            common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
        });
        let mut doc = st.tabs[st.active_tab].model.document().clone();
        if let Some(Element::Layer(layer)) = doc.layers.get_mut(0) {
            layer.children.push(std::rc::Rc::new(blue));
        }
        st.tabs[st.active_tab].model.with_txn(|m| m.set_document(doc));
        let m = &st.tabs[st.active_tab].model;
        let (x, y) = (220.0 * m.zoom_level + m.view_offset_x, 20.0 * m.zoom_level + m.view_offset_y);
        assert!(!st.try_pick_gradient_stop(x, y), "unarmed, the press is the tool's");
        st.gradient_panel.selected_stop_index = 0;
        // The shipped button arms it, through the web's click route.
        fn by_id<'a>(n: &'a serde_json::Value, id: &str) -> Option<&'a serde_json::Value> {
            if n.get("id").and_then(|v| v.as_str()) == Some(id) {
                return Some(n);
            }
            match n {
                serde_json::Value::Object(m) => m.values().find_map(|v| by_id(v, id)),
                serde_json::Value::Array(a) => a.iter().find_map(|v| by_id(v, id)),
                _ => None,
            }
        }
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace");
        let button = by_id(ws.panel("gradient_panel_content").unwrap(), "grad_eyedropper_button").expect("the button");
        let ctx = serde_json::json!({"panel": {}});
        let _ = run_click_behaviors(&resolve_click_behaviors(button, &ctx, "click"), &ctx, &mut st);
        assert!(st.gradient_panel.picking, "the eyedropper button arms the pick");
        assert!(st.try_pick_gradient_stop(x, y), "armed, the press is the pick's");
        assert!(!st.gradient_panel.picking, "one shot");
        let doc = st.tabs[st.active_tab].model.document();
        let g = doc.get_element(&vec![0usize, 0]).unwrap().fill_gradient().cloned().expect("a gradient on the red rect");
        assert_eq!(g.stops.iter().map(|s| s.color.to_hex()).collect::<Vec<_>>(), vec!["0000ff", "ffffff"]);
        assert_eq!(doc.selection.len(), 1, "the selection is untouched");
    }

    #[test]
    fn a_web_slider_drag_edits_the_selections_stops_not_the_panels_last_ones() {
        // The web panel shows the selection's gradient (`live_panel_state_table`),
        // so a drag on it must edit THOSE stops. Nothing here syncs the panel
        // struct first, as nothing does in the app.
        use crate::geometry::element::{Color, Gradient, GradientStop};
        use serde_json::json;
        let red = Color::rgb(1.0, 0.0, 0.0);
        let blue = Color::rgb(0.0, 0.0, 1.0);
        let stop = |c: Color, loc: f64| GradientStop { color: c, opacity: 100.0, location: loc, midpoint_to_next: 40.0 };
        let mut st = AppState::new();
        st.fill_on_top = true;
        select_first_rect(&mut st, Some(Gradient {
            stops: vec![stop(red, 0.0), stop(blue, 100.0)],
            ..Gradient::default()
        }));
        assert_eq!(st.gradient_slider_gesture("press", &json!({"index": 0, "location": 0})), Ok(true));
        assert_eq!(st.gradient_slider_gesture("release", &json!({"location": 30, "dy": 0})), Ok(true));
        let g = st.tabs[st.active_tab].model.document().get_element(&vec![0usize, 0]).unwrap()
            .fill_gradient().cloned().unwrap();
        assert_eq!(g.stops.iter().map(|s| (s.color, s.location, s.midpoint_to_next)).collect::<Vec<_>>(),
                   vec![(red, 30.0, 40.0), (blue, 100.0, 40.0)]);
    }

    #[test]
    fn a_web_stop_combo_edits_the_selections_stops_not_the_panels_last_ones() {
        use crate::geometry::element::{Color, Gradient, GradientStop};
        let red = Color::rgb(1.0, 0.0, 0.0);
        let blue = Color::rgb(0.0, 0.0, 1.0);
        let stop = |c: Color, loc: f64| GradientStop { color: c, opacity: 100.0, location: loc, midpoint_to_next: 40.0 };
        let mut st = AppState::new();
        st.fill_on_top = true;
        select_first_rect(&mut st, Some(Gradient {
            stops: vec![stop(red, 0.0), stop(blue, 100.0)],
            ..Gradient::default()
        }));
        st.gradient_panel.selected_stop_index = 0;
        let mut m = serde_json::Map::new();
        m.insert("gradient_stop_opacity".into(), serde_json::json!(25));
        apply_set_effects(&m, &mut st);
        let g = st.tabs[st.active_tab].model.document().get_element(&vec![0usize, 0]).unwrap()
            .fill_gradient().cloned().unwrap();
        assert_eq!(g.stops.iter().map(|s| (s.color, s.opacity)).collect::<Vec<_>>(),
                   vec![(red, 25.0), (blue, 100.0)]);
    }

    #[test]
    fn the_web_slider_shows_its_drag_preview_and_its_selected_stop() {
        // The web slider draws `panel.*` from `live_panel_state_table`, which
        // lays the selection's gradient over the panel. While a gesture
        // stands, the panel struct is its preview (as the engine scope lets
        // the store's stops stand over the document's), and the selected
        // stop and midpoint are the struct's at all times: the keys act on
        // them, so the slider must show them.
        use crate::geometry::element::{Color, Gradient, GradientStop};
        use crate::interpreter::gradient_host::GRADIENT_PANEL;
        use crate::workspace::dock_panel::live_panel_state_table;
        use serde_json::json;
        let stop = |c: Color, loc: f64| GradientStop { color: c, opacity: 100.0, location: loc, midpoint_to_next: 40.0 };
        let mut st = AppState::new();
        st.fill_on_top = true;
        select_first_rect(&mut st, Some(Gradient {
            stops: vec![stop(Color::rgb(1.0, 0.0, 0.0), 0.0), stop(Color::rgb(0.0, 0.0, 1.0), 100.0)],
            ..Gradient::default()
        }));
        let shown = |st: &AppState, k: &str| live_panel_state_table(st)[GRADIENT_PANEL][k].clone();
        let first_location = |st: &AppState| shown(st, "stops")[0]["location"].as_f64();
        assert_eq!(st.gradient_slider_gesture("press", &json!({"index": 0, "location": 0})), Ok(true));
        assert_eq!(st.gradient_slider_gesture("drag", &json!({"location": 30, "dy": 0})), Ok(true));
        assert_eq!(first_location(&st), Some(30.0), "mid-drag the slider shows the preview");
        assert_eq!(shown(&st, "selected_stop_index"), json!(0));
        assert_eq!(st.gradient_slider_gesture("release", &json!({"location": 35, "dy": 0})), Ok(true));
        assert_eq!(first_location(&st), Some(35.0), "after the release, the document's");
        assert_eq!(shown(&st, "selected_stop_index"), json!(0), "the pressed stop stays selected");
        // With no gesture standing the stops are the selection's, never the
        // struct's last ones: a gradient set by another route shows at once.
        select_first_rect(&mut st, Some(Gradient {
            stops: vec![stop(Color::BLACK, 10.0), stop(Color::WHITE, 90.0)],
            ..Gradient::default()
        }));
        assert_eq!(first_location(&st), Some(10.0));
        assert_eq!(st.gradient_slider_gesture("press_midpoint", &json!({"pair": 0, "location": 50})), Ok(true));
        assert_eq!((shown(&st, "selected_stop_index"), shown(&st, "selected_midpoint_index")), (json!(-1), json!(0)));
    }

    /// GRADIENT.md §Multi-selection on the web: a field edit on a MIXED
    /// selection sets that field on each member's own gradient, and a stop
    /// combo starts from the first member's stops and overwrites only stops.
    #[test]
    fn a_web_edit_on_a_mixed_selection_keeps_each_members_own_fields() {
        use crate::geometry::element::{Color, Element, Gradient, GradientStop};
        let red = Color::rgb(1.0, 0.0, 0.0);
        let blue = Color::rgb(0.0, 0.0, 1.0);
        let stop = |c: Color, loc: f64| GradientStop { color: c, opacity: 100.0, location: loc, midpoint_to_next: 50.0 };
        let mut st = AppState::new();
        st.fill_on_top = true;
        select_first_rect(&mut st, Some(Gradient { stops: vec![stop(red, 0.0), stop(blue, 100.0)], angle: 30.0, ..Gradient::default() }));
        let mut doc = st.tabs[st.active_tab].model.document().clone();
        let mut second = (*doc.get_element(&vec![0, 0]).unwrap()).clone();
        if let Element::Rect(ref mut r) = second {
            r.fill_gradient = Some(Box::new(Gradient { stops: vec![stop(blue, 0.0), stop(red, 100.0)], ..Gradient::default() }));
        }
        if let Some(Element::Layer(layer)) = doc.layers.get_mut(0) {
            layer.children.push(std::rc::Rc::new(second));
        }
        doc.selection = vec![ElementSelection::all(vec![0, 0]), ElementSelection::all(vec![0, 1])];
        st.tabs[st.active_tab].model.set_document_for_test(doc);
        let gradient = |st: &AppState, i: usize| st.tabs[st.active_tab].model.document()
            .get_element(&vec![0usize, i]).unwrap().fill_gradient().cloned().unwrap();
        let set = |k: &str, v: serde_json::Value| { let mut m = serde_json::Map::new(); m.insert(k.into(), v); m };
        apply_set_effects(&set("gradient_dither", serde_json::json!(true)), &mut st);
        assert_eq!((gradient(&st, 0).dither, gradient(&st, 0).stops[0].color, gradient(&st, 0).angle), (true, red, 30.0));
        assert_eq!((gradient(&st, 1).dither, gradient(&st, 1).stops[0].color, gradient(&st, 1).angle), (true, blue, 0.0));
        st.gradient_panel.selected_stop_index = 0;
        apply_set_effects(&set("gradient_stop_opacity", serde_json::json!(25)), &mut st);
        for i in 0..2 {
            assert_eq!(gradient(&st, i).stops.iter().map(|s| (s.color, s.opacity)).collect::<Vec<_>>(),
                       vec![(red, 25.0), (blue, 100.0)], "member {i} takes the first member's stops");
        }
        assert_eq!((gradient(&st, 0).angle, gradient(&st, 1).angle), (30.0, 0.0), "only the stops are overwritten");
    }

    #[test]
    fn a_web_gradient_field_edit_keeps_the_selections_stops() {
        use crate::geometry::element::{Color, Gradient, GradientStop};
        let red = Color::rgb(1.0, 0.0, 0.0);
        let blue = Color::rgb(0.0, 0.0, 1.0);
        let stop = |c: Color, loc: f64| GradientStop { color: c, opacity: 100.0, location: loc, midpoint_to_next: 40.0 };
        let mut st = AppState::new();
        st.fill_on_top = true;
        select_first_rect(&mut st, Some(Gradient {
            stops: vec![stop(red, 0.0), stop(blue, 100.0)],
            dither: true,
            ..Gradient::default()
        }));
        let mut m = serde_json::Map::new();
        m.insert("gradient_angle".into(), serde_json::json!(45));
        apply_set_effects(&m, &mut st);
        let g = st.tabs[st.active_tab].model.document().get_element(&vec![0usize, 0]).unwrap()
            .fill_gradient().cloned().unwrap();
        assert_eq!(g.angle, 45.0);
        assert!(g.dither, "an angle edit leaves the other fields");
        assert_eq!(g.stops.iter().map(|s| (s.color, s.location)).collect::<Vec<_>>(),
                   vec![(red, 0.0), (blue, 100.0)]);
    }

    #[test]
    fn apply_gradient_panel_writes_fill_gradient() {
        use crate::geometry::element::{
            Color, Element, GradientStop, GradientType, GradientMethod, StrokeSubMode,
        };
        let mut st = AppState::new();
        st.fill_on_top = true;
        select_first_rect(&mut st, None);
        // Configure panel state, then apply.
        st.gradient_panel.gtype = "radial".into();
        st.gradient_panel.angle = 90.0;
        st.gradient_panel.aspect_ratio = 150.0;
        st.gradient_panel.method = "smooth".into();
        st.gradient_panel.dither = true;
        st.gradient_panel.stroke_sub_mode = "across".into();
        st.gradient_panel.stops = vec![
            GradientStop { color: Color::rgb(1.0, 0.0, 0.0), opacity: 100.0, location: 0.0,   midpoint_to_next: 50.0 },
            GradientStop { color: Color::rgb(0.0, 1.0, 0.0), opacity: 100.0, location: 100.0, midpoint_to_next: 50.0 },
        ];
        st.gradient_panel.preview_state = true; // pretend we're promoting
        st.apply_gradient_panel_keys(&["gradient_type", "gradient_angle", "gradient_aspect_ratio",
                                       "gradient_method", "gradient_dither", "gradient_stroke_sub_mode",
                                       "gradient_stops"]);
        // Preview-state cleared after first edit.
        assert!(!st.gradient_panel.preview_state);
        // Element gained a fill_gradient with the panel values.
        let elem = st.tabs[st.active_tab].model.document().get_element(&vec![0usize, 0]).unwrap();
        let g = elem.fill_gradient().expect("fill_gradient should be set");
        assert_eq!(g.gtype, GradientType::Radial);
        assert_eq!(g.angle, 90.0);
        assert_eq!(g.aspect_ratio, 150.0);
        assert_eq!(g.method, GradientMethod::Smooth);
        assert!(g.dither);
        assert_eq!(g.stroke_sub_mode, StrokeSubMode::Across);
        assert_eq!(g.stops.len(), 2);
    }

    #[test]
    fn demote_gradient_panel_clears_fill_gradient() {
        use crate::geometry::element::{
            Color, Gradient, GradientStop, GradientType, GradientMethod, StrokeSubMode,
        };
        let g = Gradient {
            gtype: GradientType::Linear,
            angle: 0.0,
            aspect_ratio: 100.0,
            method: GradientMethod::Classic,
            dither: false,
            stroke_sub_mode: StrokeSubMode::Within,
            stops: vec![
                GradientStop { color: Color::rgb(1.0, 0.0, 0.0), opacity: 100.0, location: 0.0,   midpoint_to_next: 50.0 },
                GradientStop { color: Color::WHITE, opacity: 100.0, location: 100.0, midpoint_to_next: 50.0 },
            ],
            nodes: Vec::new(),
            ..Gradient::default()
        };
        let mut st = AppState::new();
        st.fill_on_top = true;
        select_first_rect(&mut st, Some(g));
        // Sanity: gradient is set.
        let elem = st.tabs[st.active_tab].model.document().get_element(&vec![0usize, 0]).unwrap();
        assert!(elem.fill_gradient().is_some());
        st.demote_gradient_panel_selection();
        // After demote, fill_gradient is None.
        let elem = st.tabs[st.active_tab].model.document().get_element(&vec![0usize, 0]).unwrap();
        assert!(elem.fill_gradient().is_none());
        // The element's solid fill is untouched.
        assert!(elem.fill().is_some());
    }

    #[test]
    fn sync_gradient_panel_no_selection_keeps_defaults() {
        let mut st = AppState::new();
        st.fill_on_top = true;
        // Set up a tab without selecting anything.
        if st.tabs.is_empty() {
            use crate::workspace::app_state::TabState;
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        // Mutate the panel so we can detect that sync didn't touch it.
        st.gradient_panel.gtype = "radial".into();
        st.sync_gradient_panel_from_selection();
        assert_eq!(st.gradient_panel.gtype, "radial");
    }

    #[test]
    fn sync_paragraph_panel_reads_wrapper_into_typed_struct() {
        use crate::geometry::element::Element;
        let mut st = AppState::new();
        select_first_text(&mut st);
        // Hand-craft wrapper with attrs without going through apply.
        let path = vec![0, 0];
        let doc = st.tabs[st.active_tab].model.document().clone();
        let new_elem = if let Some(Element::Text(t)) = doc.get_element(&path) {
            let mut new_t = t.clone();
            new_t.tspans[0].jas_left_indent = Some(36.0);
            new_t.tspans[0].text_align = Some("justify".into());
            new_t.tspans[0].text_align_last = Some("right".into());
            new_t.tspans[0].jas_list_style = Some("num-decimal".into());
            Element::Text(new_t)
        } else { panic!() };
        let new_doc = doc.replace_element(&path, new_elem);
        st.tabs[st.active_tab].model.set_document_for_test(new_doc);
        st.sync_paragraph_panel_from_selection();
        assert_eq!(st.paragraph_panel.left_indent, 36.0);
        assert!(st.paragraph_panel.justify_right);
        assert!(!st.paragraph_panel.align_left);
        assert_eq!(st.paragraph_panel.numbered_list, "num-decimal");
        assert_eq!(st.paragraph_panel.bullets, "");
    }

    // ── Phase 8: Justification dialog OK commit ──────────────

    #[test]
    fn apply_justification_dialog_writes_non_default_attrs() {
        let mut st = AppState::new();
        select_first_text(&mut st);
        st.apply_justification_dialog_to_selection(JustificationDialogValues {
            word_spacing_min: Some(75.0),
            word_spacing_desired: Some(95.0),
            word_spacing_max: Some(150.0),
            letter_spacing_min: Some(-5.0),
            letter_spacing_desired: Some(0.0),  // default → omitted
            letter_spacing_max: Some(10.0),
            glyph_scaling_min: Some(95.0),
            glyph_scaling_desired: Some(100.0),  // default → omitted
            glyph_scaling_max: Some(105.0),
            auto_leading: Some(140.0),
            single_word_justify: Some("left".into()),
        });
        let elem = st.tabs[st.active_tab].model.document()
            .get_element(&vec![0usize, 0]).unwrap();
        if let crate::geometry::element::Element::Text(t) = elem {
            let w = &t.tspans[0];
            assert_eq!(w.jas_word_spacing_min, Some(75.0));
            assert_eq!(w.jas_word_spacing_desired, Some(95.0));
            assert_eq!(w.jas_word_spacing_max, Some(150.0));
            assert_eq!(w.jas_letter_spacing_min, Some(-5.0));
            assert_eq!(w.jas_letter_spacing_desired, None);  // identity-omit
            assert_eq!(w.jas_letter_spacing_max, Some(10.0));
            assert_eq!(w.jas_glyph_scaling_min, Some(95.0));
            assert_eq!(w.jas_glyph_scaling_desired, None);  // identity-omit
            assert_eq!(w.jas_glyph_scaling_max, Some(105.0));
            assert_eq!(w.jas_auto_leading, Some(140.0));
            assert_eq!(w.jas_single_word_justify.as_deref(), Some("left"));
        }
    }

    #[test]
    fn apply_justification_dialog_all_defaults_writes_nothing() {
        // All spec defaults → every wrapper attr stays None per the
        // identity-value rule.
        let mut st = AppState::new();
        select_first_text(&mut st);
        st.apply_justification_dialog_to_selection(JustificationDialogValues {
            word_spacing_min: Some(80.0),
            word_spacing_desired: Some(100.0),
            word_spacing_max: Some(133.0),
            letter_spacing_min: Some(0.0),
            letter_spacing_desired: Some(0.0),
            letter_spacing_max: Some(0.0),
            glyph_scaling_min: Some(100.0),
            glyph_scaling_desired: Some(100.0),
            glyph_scaling_max: Some(100.0),
            auto_leading: Some(120.0),
            single_word_justify: Some("justify".into()),
        });
        let elem = st.tabs[st.active_tab].model.document()
            .get_element(&vec![0usize, 0]).unwrap();
        if let crate::geometry::element::Element::Text(t) = elem {
            let w = &t.tspans[0];
            assert_eq!(w.jas_word_spacing_min, None);
            assert_eq!(w.jas_word_spacing_desired, None);
            assert_eq!(w.jas_word_spacing_max, None);
            assert_eq!(w.jas_letter_spacing_min, None);
            assert_eq!(w.jas_letter_spacing_desired, None);
            assert_eq!(w.jas_letter_spacing_max, None);
            assert_eq!(w.jas_glyph_scaling_min, None);
            assert_eq!(w.jas_glyph_scaling_desired, None);
            assert_eq!(w.jas_glyph_scaling_max, None);
            assert_eq!(w.jas_auto_leading, None);
            assert_eq!(w.jas_single_word_justify, None);
        }
    }

    /// PARAGRAPH.md §Justification Dialog, "Mixed selection": a field the
    /// dialog opened BLANK (the paragraphs differ) and the person did not
    /// touch is still null at OK, and leaves each paragraph's own value. An
    /// edited field writes to all. Until 2026-10-15 a null CLEARED the
    /// attribute, which reset the differing values to the default.
    #[test]
    fn a_blank_justification_field_at_ok_leaves_each_paragraph_its_own_value() {
        let svg = include_str!("../../../test_fixtures/svg/paragraph_justified_mixed.svg");
        let mut st = AppState::new();
        st.add_tab(crate::workspace::app_state::TabState::new());
        st.tabs[st.active_tab].model = crate::document::model::Model::new(
            crate::geometry::svg::svg_to_document(svg), None);
        crate::document::controller::Controller::select_all(&mut st.tabs[st.active_tab].model);
        let wrappers = |st: &AppState| -> Vec<(Option<f64>, Option<f64>)> {
            crate::interpreter::paragraph_host::selected_wrappers(st.tabs[st.active_tab].model.document())
                .iter().map(|w| (w.jas_word_spacing_min, w.jas_word_spacing_desired)).collect()
        };
        assert_eq!(wrappers(&st), vec![(Some(70.0), Some(95.0)), (Some(85.0), Some(95.0))], "the control: two paragraphs differ in min");
        st.apply_justification_dialog_to_selection(JustificationDialogValues {
            word_spacing_min: None, word_spacing_desired: Some(90.0), word_spacing_max: Some(140.0),
            letter_spacing_min: Some(0.0), letter_spacing_desired: Some(0.0), letter_spacing_max: Some(0.0),
            glyph_scaling_min: Some(100.0), glyph_scaling_desired: Some(100.0), glyph_scaling_max: Some(100.0),
            auto_leading: Some(110.0), single_word_justify: Some("left".into()),
        });
        assert_eq!(wrappers(&st), vec![(Some(70.0), Some(90.0)), (Some(85.0), Some(90.0))],
                   "the blank min is untouched on each paragraph; the edited desired writes to both");
    }

    /// The Hyphenation dialog's twin of the Justification rule: a field it
    /// opened BLANK (the paragraphs differ) and the person did not touch is
    /// null at OK and leaves each paragraph's own value; an edited field
    /// writes to all.
    #[test]
    fn a_blank_hyphenation_field_at_ok_leaves_each_paragraph_its_own_value() {
        let svg = include_str!("../../../test_fixtures/svg/paragraph_hyphenated_mixed.svg");
        let mut st = AppState::new();
        st.add_tab(crate::workspace::app_state::TabState::new());
        st.tabs[st.active_tab].model = crate::document::model::Model::new(
            crate::geometry::svg::svg_to_document(svg), None);
        crate::document::controller::Controller::select_all(&mut st.tabs[st.active_tab].model);
        let wrappers = |st: &AppState| -> Vec<(Option<f64>, Option<f64>)> {
            crate::interpreter::paragraph_host::selected_wrappers(st.tabs[st.active_tab].model.document())
                .iter().map(|w| (w.jas_hyphenate_min_word, w.jas_hyphenate_min_before)).collect()
        };
        assert_eq!(wrappers(&st), vec![(Some(8.0), Some(4.0)), (Some(8.0), Some(5.0))], "the control: min-before differs");
        st.apply_hyphenation_dialog_to_selection(HyphenationDialogValues {
            hyphenate: Some(true), min_word: Some(9.0), min_before: None, min_after: Some(3.0),
            limit: Some(0.0), zone: Some(0.0), bias: Some(0.0), capitalized: Some(true),
        });
        assert_eq!(wrappers(&st), vec![(Some(9.0), Some(4.0)), (Some(9.0), Some(5.0))],
                   "the blank min-before is untouched on each paragraph; the edited min-word writes to both");
    }

    // ── Phase 9: Hyphenation dialog OK commit ────────────────

    #[test]
    fn apply_hyphenation_dialog_writes_non_default_attrs() {
        let mut st = AppState::new();
        select_first_text(&mut st);
        st.apply_hyphenation_dialog_to_selection(HyphenationDialogValues {
            hyphenate: Some(true),
            min_word: Some(8.0),
            min_before: Some(3.0),
            min_after: Some(2.0),  // default → omitted
            limit: Some(2.0),
            zone: Some(36.0),
            bias: Some(0.0),  // default → omitted
            capitalized: Some(true),
        });
        let elem = st.tabs[st.active_tab].model.document()
            .get_element(&vec![0usize, 0]).unwrap();
        if let crate::geometry::element::Element::Text(t) = elem {
            let w = &t.tspans[0];
            assert_eq!(w.jas_hyphenate, Some(true));
            assert_eq!(w.jas_hyphenate_min_word, Some(8.0));
            assert_eq!(w.jas_hyphenate_min_before, Some(3.0));
            assert_eq!(w.jas_hyphenate_min_after, None);  // identity-omit
            assert_eq!(w.jas_hyphenate_limit, Some(2.0));
            assert_eq!(w.jas_hyphenate_zone, Some(36.0));
            assert_eq!(w.jas_hyphenate_bias, None);  // identity-omit
            assert_eq!(w.jas_hyphenate_capitalized, Some(true));
        }
        // Master mirror: panel.hyphenate updated to dialog value.
        assert!(st.paragraph_panel.hyphenate);
    }

    #[test]
    fn apply_hyphenation_dialog_all_defaults_writes_nothing() {
        // All spec defaults → every wrapper attr stays None per the
        // identity-value rule.
        let mut st = AppState::new();
        select_first_text(&mut st);
        st.apply_hyphenation_dialog_to_selection(HyphenationDialogValues {
            hyphenate: Some(false),
            min_word: Some(6.0),
            min_before: Some(2.0),
            min_after: Some(2.0),
            limit: Some(0.0),
            zone: Some(0.0),
            bias: Some(0.0),
            capitalized: Some(false),
        });
        let elem = st.tabs[st.active_tab].model.document()
            .get_element(&vec![0usize, 0]).unwrap();
        if let crate::geometry::element::Element::Text(t) = elem {
            let w = &t.tspans[0];
            assert_eq!(w.jas_hyphenate, None);
            assert_eq!(w.jas_hyphenate_min_word, None);
            assert_eq!(w.jas_hyphenate_min_before, None);
            assert_eq!(w.jas_hyphenate_min_after, None);
            assert_eq!(w.jas_hyphenate_limit, None);
            assert_eq!(w.jas_hyphenate_zone, None);
            assert_eq!(w.jas_hyphenate_bias, None);
            assert_eq!(w.jas_hyphenate_capitalized, None);
        }
    }

    /// The Hyphenation dialog's declared defaults ARE what an unattributed
    /// paragraph renders with (ruled 2026-10-15, A2: 6 / 2 / 2, the layouts'
    /// values). Derived from the dialog's YAML, never typed: OK on the
    /// defaults writes no attribute, and the layout reads an absent attribute
    /// as the same value, so the dialog never shows one number while the
    /// paragraph renders another.
    #[test]
    fn the_hyphenation_dialogs_defaults_are_what_an_unattributed_paragraph_renders() {
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        let state = &ws.dialog("paragraph_hyphenation").unwrap()["state"];
        let def = |k: &str| state[k]["default"].as_f64().unwrap_or_else(|| panic!("{k} has a numeric default"));
        let (word, before, after) = (def("hyphenate_min_word"), def("hyphenate_min_before"), def("hyphenate_min_after"));
        // (1) OK on the defaults writes nothing.
        let mut st = AppState::new();
        select_first_text(&mut st);
        st.apply_hyphenation_dialog_to_selection(HyphenationDialogValues {
            hyphenate: Some(true),
            min_word: Some(word), min_before: Some(before), min_after: Some(after),
            limit: Some(def("hyphenate_limit")), zone: Some(def("hyphenate_zone")),
            bias: Some(def("hyphenate_bias")), capitalized: Some(false),
        });
        let elem = st.tabs[st.active_tab].model.document().get_element(&vec![0usize, 0]).unwrap();
        let crate::geometry::element::Element::Text(t) = elem else { panic!("the fixture is text") };
        let w = &t.tspans[0];
        assert_eq!(w.jas_hyphenate, Some(true), "the control: the dialog's master switch was written");
        assert_eq!((w.jas_hyphenate_min_word, w.jas_hyphenate_min_before, w.jas_hyphenate_min_after),
                   (None, None, None), "OK on the declared defaults writes no attribute");
        // (2) The layout reads those absent attributes as the declared defaults.
        let seg = crate::algorithms::text_layout_paragraph::build_segments_from_text(&t.tspans, &t.content(), true);
        let seg = seg.first().expect("one paragraph segment");
        assert_eq!((seg.hyphenate_min_word as f64, seg.hyphenate_min_before as f64, seg.hyphenate_min_after as f64),
                   (word, before, after), "an unattributed paragraph renders with the dialog's defaults");
    }

    // ── active_document canvas-selection view ─────────────────
    //
    // Exposes has_selection / selection_count / element_selection for
    // bind.disabled predicates (Align panel Phase 0a).

    use crate::document::document::ElementSelection;

    #[test]
    fn active_document_view_no_tabs_yields_no_selection() {
        let mut st = AppState::new();
        st.tabs.clear();
        st.active_tab = 0;
        assert!(st.layers_panel_selection().is_empty());
        assert!(st.panel_selections_mut().is_none());
        let view = build_active_document_view(&st);
        assert_eq!(view["has_selection"], serde_json::json!(false));
        assert_eq!(view["selection_count"], serde_json::json!(0));
        assert_eq!(view["element_selection"], serde_json::json!([]));
        assert_eq!(view["layers_panel_selection_groupable"], serde_json::json!(false));
    }

    /// `runtime_contexts.yaml`: with no tab open, `paragraph_wrappers` holds
    /// all nineteen Justification and Hyphenation fields at their declared
    /// defaults, matching `paragraph_dialog_values(&Document::default())`.
    #[test]
    fn active_document_view_no_tabs_publishes_default_paragraph_wrappers() {
        let mut st = AppState::new();
        st.tabs.clear();
        st.active_tab = 0;
        let view = build_active_document_view(&st);
        let expected = serde_json::Value::Object(
            crate::interpreter::paragraph_host::paragraph_dialog_values(
                &crate::document::document::Document::default(),
            ),
        );
        let pw = &view["paragraph_wrappers"];
        assert_eq!(pw, &expected);
        assert_eq!(pw.as_object().map(|m| m.len()), Some(19));
    }

    /// The per-document recent colours are `active_document.recent_colors`
    /// (`runtime_contexts.yaml`): the active tab's model list, and an empty
    /// list with no tab. Until 2026-10-12 they were a panel override instead.
    #[test]
    fn active_document_view_publishes_the_tabs_recent_colours() {
        let mut st = AppState::new();
        st.tabs.clear();
        st.active_tab = 0;
        assert_eq!(build_active_document_view(&st)["recent_colors"], serde_json::json!([]));
        let mut st = make_state_with_layers(vec![("A".into(), Visibility::Preview, false)]);
        st.tabs[st.active_tab].model.recent_colors = vec!["#112233".into(), "#445566".into()];
        assert_eq!(build_active_document_view(&st)["recent_colors"],
                   serde_json::json!(["#112233", "#445566"]));
    }

    #[test]
    fn active_document_view_empty_selection_yields_no_selection() {
        let st = make_state_with_layers(vec![("A".into(), Visibility::Preview, false)]);
        let view = build_active_document_view(&st);
        assert_eq!(view["has_selection"], serde_json::json!(false));
        assert_eq!(view["selection_count"], serde_json::json!(0));
        assert_eq!(view["element_selection"], serde_json::json!([]));
    }

    #[test]
    fn active_document_view_selection_count_matches_selection_length() {
        let mut st = make_state_with_layers(vec![("A".into(), Visibility::Preview, false)]);
        let mut doc = st.tabs[st.active_tab].model.document().clone();
        doc.selection = vec![
            ElementSelection::all(vec![0]),
            ElementSelection::all(vec![0, 1]),
            ElementSelection::all(vec![0, 2]),
        ];
        st.tabs[st.active_tab].model.set_document_for_test(doc);
        let view = build_active_document_view(&st);
        assert_eq!(view["has_selection"], serde_json::json!(true));
        assert_eq!(view["selection_count"], serde_json::json!(3));
    }

    /// W2b-13b, fork F-I. A selected symbol REFERENCE is `Element::Live` and is
    /// not a compound shape, so the web view does not enable Expand for it. The
    /// view reads `boolean_host::selection_has_compound_shape`, the one definition.
    #[test]
    fn active_document_view_compound_predicate_is_false_for_a_reference() {
        use crate::geometry::element::CommonProps;
        use crate::geometry::live::{ElementRef, LiveVariant, ReferenceElem};
        let mut st = make_state_with_layers(vec![("A".into(), Visibility::Preview, false)]);
        let reference = Element::Live(LiveVariant::Reference(
            ReferenceElem::new(ElementRef("r1".into()), CommonProps::default())));
        let m = crate::document::test_fixture::model_with(vec![reference], &[0]);
        st.tabs[st.active_tab].model.set_document_for_test(m.document().clone());
        let view = build_active_document_view(&st);
        assert_eq!(view["selection_count"], serde_json::json!(1), "the fixture selected nothing");
        assert_eq!(view["selection_has_compound_shape"], serde_json::json!(false));
    }

    /// The Symbols panel's Place Instance runs its YAML (`doc.place_instance`
    /// with `panel.selected_symbol`, which the web's app scope supplies from
    /// `symbols_selected`): a minted reference to that master is appended and
    /// selected, as ONE undo step. No master selected: nothing.
    #[test]
    fn place_instance_appends_a_reference_to_the_panel_selected_master() {
        use crate::document::test_fixture::{model_with, rect};
        let mut st = make_state_with_layers(vec![("A".into(), Visibility::Preview, false)]);
        let mut doc = model_with(vec![rect(0.0, 0.0, 10.0, 10.0)], &[]).document().clone();
        let mut master = rect(50.0, 0.0, 10.0, 10.0);
        master.common_mut().id = Some("m1".into());
        doc.symbols.push(master);
        st.tabs[st.active_tab].model.set_document_for_test(doc);
        let before = st.tabs[st.active_tab].model.document().clone();

        st.symbols_selected = None;
        let _ = dispatch_action("place_instance", &serde_json::Map::new(), &mut st);
        assert_eq!(st.tabs[st.active_tab].model.document().layers, before.layers, "no master: nothing");

        st.symbols_selected = Some("m1".into());
        let _ = dispatch_action("place_instance", &serde_json::Map::new(), &mut st);
        let doc = st.tabs[st.active_tab].model.document().clone();
        let kids = doc.layers[0].children().unwrap();
        assert_eq!(kids.len(), 2, "the instance is appended");
        match &*kids[1] {
            Element::Live(crate::geometry::live::LiveVariant::Reference(r)) => {
                assert_eq!(r.target.0, "m1");
                let id = r.common.id.clone().expect("a minted id");
                assert_ne!(id, "m1");
            }
            other => panic!("not a reference: {other:?}"),
        }
        assert_eq!(doc.selection.iter().map(|es| es.path.clone()).collect::<Vec<_>>(), vec![vec![0, 1]]);
        st.tabs[st.active_tab].model.undo();
        assert_eq!(st.tabs[st.active_tab].model.document().layers, before.layers, "one undo");
    }

    /// W2b-18. The web view publishes the Brushes panel's two gates, from the
    /// ONE definition the engine's scope also calls; with no tab, both are false.
    #[test]
    fn active_document_view_publishes_the_brushed_stroke_predicates() {
        use crate::document::test_fixture::{brushed_path, model_with};
        let mut st = make_state_with_layers(vec![("A".into(), Visibility::Preview, false)]);
        let m = model_with(vec![brushed_path(0.0, Some("default_brushes/flat_10")),
                                brushed_path(60.0, None)], &[0, 1]);
        st.tabs[st.active_tab].model.set_document_for_test(m.document().clone());
        let view = build_active_document_view(&st);
        assert_eq!(view["selection_count"], serde_json::json!(2), "the fixture selected nothing");
        assert_eq!(view["selection_has_brushed_stroke"], serde_json::json!(true));
        assert_eq!(view["selection_is_single_brushed_stroke"], serde_json::json!(false));
        st.tabs.clear();
        let empty = build_active_document_view(&st);
        assert_eq!(empty["selection_has_brushed_stroke"], serde_json::json!(false));
        assert_eq!(empty["selection_is_single_brushed_stroke"], serde_json::json!(false));
        assert!(empty.as_object().unwrap().contains_key("selection_brush_library"));
        assert!(empty.as_object().unwrap().contains_key("selection_brush_slug"));
        assert_eq!(empty["selection_brush_library"], serde_json::Value::Null);
        assert_eq!(empty["selection_brush_slug"], serde_json::Value::Null);
    }

    /// The reference-aware delete's question (`delete_selection` in
    /// actions.yaml): how many live references deleting the selection would
    /// strand. The referenced rect: 1; it and its reference together: 0; with
    /// no tab: 0.
    #[test]
    fn active_document_view_publishes_the_selection_orphan_count() {
        use crate::document::controller::Controller;
        use crate::document::test_fixture::{model_with, rect};
        let mut st = make_state_with_layers(vec![("A".into(), Visibility::Preview, false)]);
        let mut m = model_with(vec![rect(0.0, 0.0, 10.0, 10.0)], &[0]);
        crate::workspace::menu_native::make_instance(&mut m);
        let target = vec![0, 0];
        Controller::select_element(&mut m, &target);
        st.tabs[st.active_tab].model.set_document_for_test(m.document().clone());
        assert_eq!(build_active_document_view(&st)["selection_orphan_count"], serde_json::json!(1));
        Controller::set_selection(&mut m, vec![ElementSelection::all(vec![0, 0]), ElementSelection::all(vec![0, 1])]);
        st.tabs[st.active_tab].model.set_document_for_test(m.document().clone());
        assert_eq!(build_active_document_view(&st)["selection_orphan_count"], serde_json::json!(0));
        st.tabs.clear();
        assert_eq!(build_active_document_view(&st)["selection_orphan_count"], serde_json::json!(0));
    }

    #[test]
    fn active_document_view_element_selection_contains_path_markers() {
        let mut st = make_state_with_layers(vec![("A".into(), Visibility::Preview, false)]);
        let mut doc = st.tabs[st.active_tab].model.document().clone();
        doc.selection = vec![
            ElementSelection::all(vec![0]),
            ElementSelection::all(vec![0, 2]),
        ];
        st.tabs[st.active_tab].model.set_document_for_test(doc);
        let view = build_active_document_view(&st);
        let expected = serde_json::json!([
            {"__path__": [0]},
            {"__path__": [0, 2]},
        ]);
        assert_eq!(view["element_selection"], expected);
    }

    // ── Layers eye-button visibility cycle (LYR) ──────────────────
    // The cycle's three transitions and its deselect-on-invisible law are
    // pinned by the shared op fixture `test_fixtures/operations/layers_row_ops.json`
    // (item 38) in all three op layers; the eye button dispatches
    // `cycle_element_visibility`, which runs that op.

    /// The Concepts menu shows "Place Instance" and it reaches the native verb.
    /// Until 2026-09-26 the Concepts menu rendered no items in this app.
    #[test]
    fn the_concepts_menu_places_an_instance() {
        let mut st = make_state_with_layers(vec![("A".into(), Visibility::Preview, false)]);
        let mut params = serde_json::Map::new();
        params.insert("concept_id".into(), serde_json::json!("regular_polygon"));
        dispatch_action("concepts_panel_select", &params, &mut st);
        assert_eq!(st.concepts_selected.as_deref(), Some("regular_polygon"), "precondition");
        let count = |st: &AppState| match &st.tabs[st.active_tab].model.document().layers[0] {
            Element::Layer(l) => l.children.len(),
            other => panic!("expected a layer, got {other:?}"),
        };
        let before = count(&st);
        let addr = crate::workspace::workspace::PanelAddr {
            group: crate::workspace::workspace::GroupAddr { dock_id: crate::workspace::workspace::DockId(0), group_idx: 0 },
            panel_idx: 0,
        };
        let kind = crate::workspace::workspace::PanelKind::Concepts;
        let place = crate::panels::panel_menu(kind).into_iter().find_map(|item| match item {
            crate::panels::panel_menu::PanelMenuItem::Action { command: "place_concept_instance", .. } =>
                Some("place_concept_instance"),
            _ => None,
        }).expect("the Concepts menu shows Place Instance");
        crate::panels::panel_dispatch(kind, place, addr, &mut st);
        assert_eq!(count(&st), before + 1, "Place Instance adds one instance to the active layer");
    }

    #[test]
    fn active_document_view_selected_concept_present_for_single_generated() {
        // Concepts panel Slice 2 (piece A): with exactly one Generated
        // instance selected, active_document.selected_concept is the concept's
        // param schema merged with the instance's current values; null
        // otherwise (CONCEPTS.md §6.4).
        let mut st = make_state_with_layers(vec![("A".into(), Visibility::Preview, false)]);
        // Nothing selected → null.
        assert_eq!(
            build_active_document_view(&st)["selected_concept"],
            serde_json::Value::Null
        );
        // Place a Generated instance (place selects it).
        let params = serde_json::json!({ "radius": 50.0, "sides": 6.0 });
        crate::document::controller::Controller::place_concept_instance(
            &mut st.tabs[st.active_tab].model,
            "regular_polygon",
            params,
            "g1",
        );
        let view = build_active_document_view(&st);
        let sc = &view["selected_concept"];
        assert_eq!(sc["concept_id"], serde_json::json!("regular_polygon"));
        // params is the schema list, each carrying the instance's value.
        let plist = sc["params"].as_array().expect("params array");
        let sides = plist
            .iter()
            .find(|p| p["name"] == serde_json::json!("sides"))
            .expect("sides param");
        assert_eq!(sides["value"], serde_json::json!(6.0));
        // operations (CONCEPTS.md §9): the concept's named edit verbs, so the
        // panel can render a button per operation.
        let ops = sc["operations"].as_array().expect("operations array");
        let ids: Vec<&str> = ops.iter().filter_map(|o| o["id"].as_str()).collect();
        assert!(
            ids.contains(&"add_side") && ids.contains(&"remove_side"),
            "selected_concept.operations lists the concept's verbs: {ids:?}"
        );
        // violations (CONCEPTS.md §11): valid params (sides 6, radius 50) ⇒ none.
        assert_eq!(
            sc["violations"].as_array().expect("violations array").len(),
            0,
            "a valid instance has no constraint violations"
        );
    }

    #[test]
    fn active_document_view_selected_concept_reports_constraint_violations() {
        // CONCEPTS.md §11: a Generated whose params break an invariant surfaces
        // the violated constraint (id + message) in selected_concept.violations.
        let mut st = make_state_with_layers(vec![("A".into(), Visibility::Preview, false)]);
        // sides = 2 violates min_sides (needs >= 3); radius is fine.
        let params = serde_json::json!({ "radius": 50.0, "sides": 2.0 });
        crate::document::controller::Controller::place_concept_instance(
            &mut st.tabs[st.active_tab].model,
            "regular_polygon",
            params,
            "g1",
        );
        let view = build_active_document_view(&st);
        let vios = view["selected_concept"]["violations"]
            .as_array()
            .expect("violations array");
        let ids: Vec<&str> = vios.iter().filter_map(|v| v["id"].as_str()).collect();
        assert_eq!(ids, vec!["min_sides"], "min_sides is flagged: {ids:?}");
        assert!(
            vios[0]["message"].as_str().unwrap_or("").contains("at least 3 sides"),
            "the violation carries its human-readable message"
        );
    }

    #[test]
    fn promote_action_detects_and_replaces_with_generated() {
        // CONCEPTS.md §10 — the full promote flow through dispatch_action: a
        // selected regular hexagon is detected by the regular_polygon fitter and
        // replaced with a Generated{sides:6, radius:50} at ~identity placement.
        use crate::geometry::element::{CommonProps, Element, PolygonElem};
        let mut st = make_state_with_layers(vec![("A".into(), Visibility::Preview, false)]);
        // A regular hexagon (radius 50), centred at origin, first vertex on +x —
        // exactly what regular_polygon{sides:6, radius:50} generates.
        let pts: Vec<(f64, f64)> = (0..6)
            .map(|i| {
                let a = (60.0 * i as f64).to_radians();
                (50.0 * a.cos(), 50.0 * a.sin())
            })
            .collect();
        let hex = Element::Polygon(PolygonElem {
            points: pts,
            fill: None,
            stroke: None,
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
        });
        crate::document::controller::Controller::add_element(
            &mut st.tabs[st.active_tab].model,
            hex,
        );
        // Select the hexagon, then promote the selection.
        crate::document::controller::Controller::set_selection(
            &mut st.tabs[st.active_tab].model,
            vec![crate::document::document::ElementSelection::all(vec![0, 0])],
        );
        let empty = serde_json::Map::new();
        dispatch_action("promote_to_concept", &empty, &mut st);

        let el = st.tabs[st.active_tab]
            .model
            .document()
            .get_element(&vec![0, 0])
            .cloned()
            .expect("element at [0,0]");
        let Element::Live(crate::geometry::live::LiveVariant::Generated(g)) = el else {
            panic!("expected promote to produce a Generated, got {el:?}");
        };
        assert_eq!(g.concept_id, "regular_polygon");
        assert!(
            (g.params.get("sides").and_then(|v| v.as_f64()).unwrap() - 6.0).abs() < 1e-9,
            "recovered sides = 6"
        );
        assert!(
            (g.params.get("radius").and_then(|v| v.as_f64()).unwrap() - 50.0).abs() < 1e-9,
            "recovered radius = 50"
        );
        // Canonical placement (cx=cy=rotation≈0) ⇒ ~identity transform.
        let t = g.common.transform.expect("placement transform");
        assert!(
            t.e.abs() < 1e-6 && t.f.abs() < 1e-6,
            "canonical hexagon places at the origin: {t:?}"
        );
    }

    /// The Concepts panel's Place Instance runs its YAML
    /// (`doc.place_concept_instance` with `panel.selected_concept`, which the
    /// web's app scope supplies from `concepts_selected`): a generated instance
    /// with the concept's declared defaults and a minted id is appended and
    /// selected, as ONE undo step. No concept, or one the registry does not
    /// declare: nothing.
    #[test]
    fn place_concept_instance_appends_the_panel_selected_concept_with_its_defaults() {
        let mut st = make_state_with_layers(vec![("A".into(), Visibility::Preview, false)]);
        let before = st.tabs[st.active_tab].model.document().clone();
        for none in [None, Some("no_such_concept")] {
            st.concepts_selected = none.map(String::from);
            let _ = dispatch_action("place_concept_instance", &serde_json::Map::new(), &mut st);
            assert_eq!(st.tabs[st.active_tab].model.document().layers, before.layers, "{none:?}: nothing");
        }
        st.concepts_selected = Some("star".into());
        let _ = dispatch_action("place_concept_instance", &serde_json::Map::new(), &mut st);
        let doc = st.tabs[st.active_tab].model.document().clone();
        let kids = doc.layers[0].children().unwrap();
        assert_eq!(kids.len(), 1, "the instance is appended");
        match &*kids[0] {
            Element::Live(crate::geometry::live::LiveVariant::Generated(g)) => {
                assert_eq!(g.concept_id, "star");
                assert_eq!(g.params, serde_json::json!({"points": 5, "outer": 50, "inner": 20}),
                    "the concept's declared defaults (workspace/concepts/star.yaml)");
                assert!(g.common.id.is_some(), "a minted id");
            }
            other => panic!("not a generated instance: {other:?}"),
        }
        assert_eq!(doc.selection.iter().map(|es| es.path.clone()).collect::<Vec<_>>(), vec![vec![0, 0]]);
        st.tabs[st.active_tab].model.undo();
        assert_eq!(st.tabs[st.active_tab].model.document().layers, before.layers, "one undo");
    }

    /// A Concepts-panel parameter field's commit runs its YAML
    /// (`doc.set_concept_param` with `param.name` and `param.value`): the one
    /// selected generated instance's param becomes the value, a numeric string
    /// read as its number, as ONE undo step. A value that is not a finite
    /// number, or a selection that is not one generated instance: nothing.
    #[test]
    fn set_concept_param_writes_the_one_selected_generated_instance() {
        let mut st = make_state_with_layers(vec![("A".into(), Visibility::Preview, false)]);
        st.concepts_selected = Some("star".into());
        let _ = dispatch_action("place_concept_instance", &serde_json::Map::new(), &mut st);
        let points = |st: &AppState| match &*st.tabs[st.active_tab].model.document().layers[0].children().unwrap()[0] {
            Element::Live(crate::geometry::live::LiveVariant::Generated(g)) => g.params["points"].clone(),
            other => panic!("not a generated instance: {other:?}"),
        };
        let set = |st: &mut AppState, value: serde_json::Value| {
            let mut p = serde_json::Map::new();
            p.insert("name".into(), serde_json::json!("points"));
            p.insert("value".into(), value);
            let _ = dispatch_action("set_concept_param", &p, st);
        };
        set(&mut st, serde_json::json!(7));
        assert_eq!(points(&st).as_f64(), Some(7.0));
        set(&mut st, serde_json::json!("9"));
        assert_eq!(points(&st).as_f64(), Some(9.0), "a numeric string is its number");
        for bad in [serde_json::json!("seven"), serde_json::json!("inf"), serde_json::json!("1e999"), serde_json::Value::Null] {
            set(&mut st, bad.clone());
            assert_eq!(points(&st).as_f64(), Some(9.0), "{bad}: nothing");
        }
        st.tabs[st.active_tab].model.undo();
        assert_eq!(points(&st).as_f64(), Some(7.0), "one undo per commit");
        let mut doc = st.tabs[st.active_tab].model.document().clone();
        doc.selection.clear();
        st.tabs[st.active_tab].model.set_document_for_test(doc);
        set(&mut st, serde_json::json!(11));
        assert_eq!(points(&st).as_f64(), Some(7.0), "nothing selected: nothing");
    }

    /// STATUS-jas item 24. The web's Layers menu labels resolve from the
    /// YAML's `{{if …}}` templates over the `active_document.any_layer_*`
    /// facts, in the menu's own context (no native table): "Hide All Layers"
    /// on a visible document, "Show All Layers" once every layer is hidden.
    #[test]
    fn the_layers_menu_labels_resolve_from_their_templates_on_the_web() {
        use crate::panels::panel_menu::{menu_items_from_yaml, panel_menu_ctx, PanelMenuItem};
        let mut st = make_state_with_layers(vec![("A".into(), Visibility::Preview, false)]);
        let label = |st: &AppState, cmd: &str| {
            let items = menu_items_from_yaml("layers_panel_content");
            let raw = items.iter().find(|i| i.command() == Some(cmd)).and_then(PanelMenuItem::label)
                .unwrap_or_else(|| panic!("no {cmd} row")).to_string();
            assert!(raw.contains("{{"), "the control: the YAML label is a template: {raw}");
            super::super::expr::eval_text(&raw, &panel_menu_ctx("layers_panel_content", st))
        };
        assert_eq!(label(&st, "toggle_all_layers_visibility"), "Hide All Layers");
        assert_eq!(label(&st, "toggle_all_layers_lock"), "Lock All Layers");
        let _ = dispatch_action("toggle_all_layers_visibility", &serde_json::Map::new(), &mut st);
        assert_eq!(label(&st, "toggle_all_layers_visibility"), "Show All Layers", "every layer is hidden");
        assert_eq!(label(&st, "toggle_all_layers_outline"), "Preview All Layers", "none is in preview");
    }

    /// Make Symbol runs its YAML on the web (`doc.new_symbol` + `as: master` +
    /// `set_panel_state`): the selected element becomes a master (keeping its
    /// own id when it has one, a minted one otherwise), a reference stays in
    /// its place, and the Symbols panel selects the master, ONE undo.
    #[test]
    fn new_symbol_promotes_and_panel_selects_the_master_on_the_web() {
        use crate::document::test_fixture::{model_with, rect};
        for own_id in [Some("r1"), None] {
            let mut st = make_state_with_layers(vec![("A".into(), Visibility::Preview, false)]);
            let mut r = rect(0.0, 0.0, 10.0, 10.0);
            r.common_mut().id = own_id.map(String::from);
            st.tabs[st.active_tab].model.set_document_for_test(model_with(vec![r], &[0]).document().clone());
            let before = st.tabs[st.active_tab].model.document().clone();
            st.symbols_selected = None;
            let _ = dispatch_action("new_symbol", &serde_json::Map::new(), &mut st);
            let doc = st.tabs[st.active_tab].model.document().clone();
            assert_eq!(doc.symbols.len(), 1, "{own_id:?}: one master");
            let master = doc.symbols[0].common().id.clone().expect("the master has an id");
            if let Some(id) = own_id {
                assert_eq!(master, id, "an element keeps its own id as the master's");
            }
            assert_eq!(st.symbols_selected.as_deref(), Some(master.as_str()), "{own_id:?}: the panel selects it");
            st.tabs[st.active_tab].model.undo();
            assert_eq!(st.tabs[st.active_tab].model.document().layers, before.layers, "{own_id:?}: one undo");
        }
    }

    #[test]
    fn place_concept_instance_via_dispatch_creates_generated() {
        // CONCEPTS.md §6 — the full place flow through dispatch_action (the path
        // panel buttons take at renderer.rs:4736): select a concept, then
        // dispatch place_concept_instance, and a Generated is appended. This is a
        // regression guard for the dispatch-gate bug — the native concept verbs
        // were inside a `match` gated to symbol actions only, so they never fired.
        let mut st = make_state_with_layers(vec![("A".into(), Visibility::Preview, false)]);
        let mut sel_params = serde_json::Map::new();
        sel_params.insert("concept_id".to_string(), serde_json::json!("regular_polygon"));
        dispatch_action("concepts_panel_select", &sel_params, &mut st);
        let empty = serde_json::Map::new();
        dispatch_action("place_concept_instance", &empty, &mut st);

        let el = st.tabs[st.active_tab]
            .model
            .document()
            .get_element(&vec![0, 0])
            .cloned();
        assert!(
            matches!(
                el,
                Some(crate::geometry::element::Element::Live(
                    crate::geometry::live::LiveVariant::Generated(_)
                ))
            ),
            "place_concept_instance via dispatch_action should append a Generated, got {el:?}"
        );
    }

    // ─────────────────────────────────────────────────────────────
    // Artboard YAML-action integration (ARTBOARDS.md)
    // ─────────────────────────────────────────────────────────────
    //
    // These exercise the full pipeline: load workspace/actions.yaml
    // (compiled into workspace.json and include_str!'d at build),
    // dispatch each action, and assert the document-model side
    // effects landed.

    use crate::document::artboard::{Artboard, ArtboardFill};

    fn make_state_with_artboards(ids: &[&str]) -> AppState {
        use crate::workspace::app_state::TabState;
        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        let mut doc = st.tabs[st.active_tab].model.document().clone();
        doc.artboards = ids
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let mut a = Artboard::default_with_id((*id).to_string());
                a.name = format!("Artboard {}", i + 1);
                a
            })
            .collect();
        st.tabs[st.active_tab].model.set_document_for_test(doc);
        st
    }

    fn dispatch(st: &mut AppState, action: &str, params: serde_json::Map<String, serde_json::Value>) {
        dispatch_action(action, &params, st);
    }

    fn shown_layer_names(st: &AppState) -> Vec<String> {
        st.tabs[st.active_tab]
            .model
            .document()
            .layers
            .iter()
            .map(|el| match el {
                Element::Layer(le) => le.common.name.clone().unwrap_or_default(),
                _ => String::new(),
            })
            .collect()
    }

    fn shown_artboard_ids(st: &AppState) -> Vec<String> {
        st.tabs[st.active_tab]
            .model
            .document()
            .artboards
            .iter()
            .map(|a| a.id.clone())
            .collect()
    }

    fn two_tabs_of_layers() -> AppState {
        use crate::workspace::app_state::TabState;
        let mut st = make_state_with_layers(vec![
            ("A1".into(), Visibility::Preview, false),
            ("A2".into(), Visibility::Preview, false),
        ]);
        let mut tab_b = TabState::new();
        let mut doc_b = tab_b.model.document().clone();
        doc_b.layers = ["B1", "B2", "B3"]
            .into_iter()
            .map(|name| {
                Element::Layer(LayerElem {
                    children: Vec::new(),
                    isolated_blending: false,
                    knockout_group: false,
                    common: CommonProps {
                        opacity: 1.0,
                        mode: crate::geometry::element::BlendMode::Normal,
                        transform: None,
                        locked: false,
                        visibility: Visibility::Preview,
                        mask: None,
                        tool_origin: None,
                        name: Some(name.into()),
                        id: None,
                    },
                    color: None,
                })
            })
            .collect();
        tab_b.model.set_document_for_test(doc_b);
        st.tabs.push(tab_b);
        st.active_tab = 0;
        st
    }

    fn two_tabs_of_artboards() -> AppState {
        use crate::workspace::app_state::TabState;
        let mut st = make_state_with_artboards(&["page1", "page2"]);
        let mut tab_b = TabState::new();
        let mut doc_b = tab_b.model.document().clone();
        doc_b.artboards = ["page1", "page2", "page3"]
            .into_iter()
            .enumerate()
            .map(|(i, id)| {
                let mut a = Artboard::default_with_id(id.to_string());
                a.name = format!("Artboard {}", i + 1);
                a
            })
            .collect();
        tab_b.model.set_document_for_test(doc_b);
        st.tabs.push(tab_b);
        st.active_tab = 0;
        st
    }

    fn select_layer_row(st: &mut AppState, row: usize) {
        let mut params = serde_json::Map::new();
        params.insert("path".into(), serde_json::json!([row]));
        params.insert("modifier".into(), serde_json::json!("none"));
        dispatch(st, "layers_panel_select", params);
    }

    fn select_artboard(st: &mut AppState, id: &str, modifier: &str) {
        let mut params = serde_json::Map::new();
        params.insert("artboard_id".into(), serde_json::json!(id));
        params.insert("modifier".into(), serde_json::json!(modifier));
        dispatch(st, "artboards_panel_select", params);
    }

    #[test]
    fn a_layers_row_selected_in_one_tab_does_not_act_in_another() {
        let mut st = two_tabs_of_layers();
        select_layer_row(&mut st, 1);
        assert_eq!(st.layers_panel_selection(), &[vec![1]], "positive control: A has row 1");
        st.active_tab = 1;
        assert!(st.layers_panel_selection().is_empty(), "B has no Layers selection");
        dispatch(&mut st, "delete_layer_selection", serde_json::Map::new());
        assert_eq!(shown_layer_names(&st), vec!["B1", "B2", "B3"]);
    }

    #[test]
    fn a_return_to_the_tab_restores_its_layers_selection() {
        let mut st = two_tabs_of_layers();
        select_layer_row(&mut st, 1);
        st.active_tab = 1;
        st.active_tab = 0;
        assert_eq!(st.layers_panel_selection(), &[vec![1]]);
    }

    #[test]
    fn a_layers_row_selected_in_the_second_tab_is_that_tabs_alone() {
        let mut st = two_tabs_of_layers();
        st.active_tab = 1;
        select_layer_row(&mut st, 2);
        assert_eq!(st.layers_panel_selection(), &[vec![2]], "positive control: B has row 2");
        st.active_tab = 0;
        assert!(st.layers_panel_selection().is_empty(), "A has no Layers selection");
    }

    #[test]
    fn an_artboard_selected_in_one_tab_does_not_act_in_another() {
        let mut st = two_tabs_of_artboards();
        select_artboard(&mut st, "page1", "none");
        assert_eq!(st.artboards_panel_selection(), &["page1"]);
        assert_eq!(st.artboards_panel_anchor().as_deref(), Some("page1"));
        st.active_tab = 1;
        assert!(st.artboards_panel_selection().is_empty(), "B has no Artboards selection");
        assert_eq!(st.artboards_panel_anchor(), None, "B has no Artboards anchor");
        dispatch(&mut st, "delete_artboards", serde_json::Map::new());
        assert_eq!(shown_artboard_ids(&st), vec!["page1", "page2", "page3"]);
    }

    #[test]
    fn a_return_to_the_tab_restores_its_artboards_selection_and_anchor() {
        let mut st = two_tabs_of_artboards();
        select_artboard(&mut st, "page1", "none");
        select_artboard(&mut st, "page2", "meta");
        st.active_tab = 1;
        st.active_tab = 0;
        assert_eq!(st.artboards_panel_selection(), &["page1", "page2"]);
        assert_eq!(st.artboards_panel_anchor().as_deref(), Some("page2"));
    }

    #[test]
    fn an_artboard_selected_in_the_second_tab_is_that_tabs_alone() {
        let mut st = two_tabs_of_artboards();
        st.active_tab = 1;
        select_artboard(&mut st, "page3", "none");
        select_artboard(&mut st, "page1", "shift");
        assert_eq!(st.artboards_panel_selection(), &["page1", "page2", "page3"]);
        assert_eq!(st.artboards_panel_anchor().as_deref(), Some("page3"));
        st.active_tab = 0;
        assert!(st.artboards_panel_selection().is_empty(), "A has no Artboards selection");
        assert_eq!(st.artboards_panel_anchor(), None, "A has no Artboards anchor");
    }

    #[test]
    fn the_artboard_tool_reads_the_shown_tabs_artboards_selection() {
        let mut st = two_tabs_of_artboards();
        select_artboard(&mut st, "page1", "none");
        let facts_a = st.artboard_tool_facts();
        assert_eq!(facts_a["artboards_panel_selection_ids"], serde_json::json!(["page1"]));
        assert_eq!(facts_a["artboards_panel_anchor"], serde_json::json!("page1"));
        st.active_tab = 1;
        let facts_b = st.artboard_tool_facts();
        assert_eq!(facts_b["artboards_panel_selection_ids"], serde_json::json!([]));
        assert_eq!(facts_b["artboards_panel_anchor"], serde_json::Value::Null);
    }

    #[test]
    fn the_live_state_map_reads_the_shown_tabs_layers_selection() {
        let mut st = two_tabs_of_layers();
        select_layer_row(&mut st, 1);
        let map_a = crate::workspace::dock_panel::build_live_state_map(&st);
        assert_eq!(map_a["_layers_panel_selection"], serde_json::json!([[1]]));
        assert_eq!(map_a["_layers_panel_sel_count"], serde_json::json!(1));
        st.active_tab = 1;
        let map_b = crate::workspace::dock_panel::build_live_state_map(&st);
        assert_eq!(map_b["_layers_panel_selection"], serde_json::json!([]));
        assert_eq!(map_b["_layers_panel_sel_count"], serde_json::json!(0));
    }

    fn twirl(st: &mut AppState, path: &[usize]) {
        let mut params = serde_json::Map::new();
        params.insert("path".into(), serde_json::json!(path));
        dispatch(st, "toggle_element_twirl", params);
    }

    fn open_rename(st: &mut AppState, row: usize) {
        let mut params = serde_json::Map::new();
        params.insert("path".into(), serde_json::json!([row]));
        dispatch(st, "rename_element", params);
    }

    fn type_rename_draft(st: &mut AppState, text: &str) {
        st.panel_view_mut().unwrap().layers_rename_draft = Some(text.to_string());
    }

    fn open_row_menu(st: &mut AppState, row: usize) {
        st.panel_view_mut().unwrap().layers_context_menu = Some((10.0, 20.0, vec![row]));
    }

    #[test]
    fn a_twirl_closed_in_one_tab_stays_open_in_another() {
        let mut st = two_tabs_of_layers();
        twirl(&mut st, &[0]);
        assert_eq!(st.layers_collapsed_paths(), vec![vec![0]], "positive control: A has [0] collapsed");
        assert_eq!(
            crate::workspace::dock_panel::build_live_state_map(&st)["_layers_collapsed_count"],
            serde_json::json!(1)
        );
        st.active_tab = 1;
        assert!(st.layers_collapsed_paths().is_empty(), "B has no closed twirl");
        assert_eq!(
            crate::workspace::dock_panel::build_live_state_map(&st)["_layers_collapsed_count"],
            serde_json::json!(0)
        );
    }

    #[test]
    fn a_return_to_the_tab_restores_its_twirls() {
        let mut st = two_tabs_of_layers();
        twirl(&mut st, &[0]);
        st.active_tab = 1;
        st.active_tab = 0;
        assert_eq!(st.layers_collapsed_paths(), vec![vec![0]]);
    }

    #[test]
    fn a_twirl_closed_in_the_second_tab_is_that_tabs_alone() {
        let mut st = two_tabs_of_layers();
        st.active_tab = 1;
        twirl(&mut st, &[2]);
        assert_eq!(st.layers_collapsed_paths(), vec![vec![2]], "positive control: B has [2] collapsed");
        st.active_tab = 0;
        assert!(st.layers_collapsed_paths().is_empty(), "A has no closed twirl");
    }

    #[test]
    fn the_reveal_in_one_tab_does_not_skip_anothers() {
        let mut st = two_tabs_of_layers();
        let sel = vec![vec![0, 1]];
        reveal_layers_selection_if_changed(&mut st, &sel);
        st.active_tab = 1;
        twirl(&mut st, &[0]);
        assert_eq!(st.layers_collapsed_paths(), vec![vec![0]], "positive control: B has [0] collapsed");
        reveal_layers_selection_if_changed(&mut st, &sel);
        assert!(st.layers_collapsed_paths().is_empty(), "B's draw opens [0] over its selected [0,1]");
    }

    #[test]
    fn a_rename_opened_in_one_tab_is_not_open_in_another() {
        let mut st = two_tabs_of_layers();
        open_rename(&mut st, 0);
        type_rename_draft(&mut st, "typed");
        assert_eq!(st.layers_renaming(), Some(vec![0]), "positive control: A is renaming [0]");
        assert_eq!(
            crate::workspace::dock_panel::build_live_state_map(&st)["_layers_renaming"],
            serde_json::json!([0])
        );
        st.active_tab = 1;
        assert_eq!(st.layers_renaming(), None, "B has no rename open");
        assert!(!crate::workspace::dock_panel::build_live_state_map(&st).contains_key("_layers_renaming"));
        commit_layer_rename(&mut st, &[0], "B1");
        assert_eq!(shown_layer_names(&st), vec!["B1", "B2", "B3"]);
    }

    #[test]
    fn a_rename_opened_in_the_second_tab_is_that_tabs_alone() {
        let mut st = two_tabs_of_layers();
        st.active_tab = 1;
        open_rename(&mut st, 2);
        assert_eq!(st.layers_renaming(), Some(vec![2]), "positive control: B is renaming [2]");
        st.active_tab = 0;
        assert_eq!(st.layers_renaming(), None, "A has no rename open");
    }

    #[test]
    fn a_new_document_leaves_an_open_rename_and_its_draft_in_their_tab() {
        use crate::workspace::app_state::TabState;
        let mut st = two_tabs_of_layers();
        open_rename(&mut st, 0);
        type_rename_draft(&mut st, "typed");
        assert_eq!(st.layers_renaming(), Some(vec![0]), "positive control: A is renaming [0]");
        st.add_tab(TabState::new());
        let new_names = shown_layer_names(&st);
        let initial = new_names[0].clone();
        commit_layer_rename(&mut st, &[0], &initial);
        assert_eq!(shown_layer_names(&st), new_names, "the new document's row keeps its name");
        st.active_tab = 0;
        assert_eq!(st.layers_renaming(), Some(vec![0]), "A's rename is still open");
        commit_layer_rename(&mut st, &[0], "A1");
        assert_eq!(shown_layer_names(&st), vec!["typed", "A2"]);
    }

    #[test]
    fn a_row_menu_opened_in_one_tab_is_not_open_in_another() {
        let mut st = two_tabs_of_layers();
        open_row_menu(&mut st, 1);
        assert_eq!(
            st.layers_context_menu().map(|(_, _, p)| p),
            Some(vec![1]),
            "positive control: A has menu on [1]"
        );
        assert_eq!(
            crate::workspace::dock_panel::build_live_state_map(&st)["_layers_context_menu"],
            serde_json::json!(true)
        );
        st.active_tab = 1;
        assert_eq!(st.layers_context_menu(), None, "B draws no row menu");
        assert!(!crate::workspace::dock_panel::build_live_state_map(&st).contains_key("_layers_context_menu"));
    }

    #[test]
    fn an_artboard_rename_opened_in_one_tab_is_not_open_in_another() {
        let mut st = two_tabs_of_artboards();
        select_artboard(&mut st, "page1", "none");
        let mut params = serde_json::Map::new();
        params.insert("artboard_id".into(), serde_json::json!("page1"));
        dispatch(&mut st, "rename_artboard", params);
        assert_eq!(st.artboards_renaming().as_deref(), Some("page1"), "positive control: A is renaming page1");
        st.active_tab = 1;
        assert_eq!(st.artboards_renaming(), None, "B's page1 shows no rename field");
    }

    fn solo(st: &mut AppState, row: usize) {
        let mut params = serde_json::Map::new();
        params.insert("path".into(), serde_json::json!([row]));
        dispatch(st, "solo_element_visibility", params);
    }

    fn shown_visibilities(st: &AppState) -> Vec<Visibility> {
        st.tabs[st.active_tab]
            .model
            .document()
            .layers
            .iter()
            .map(|el| el.common().visibility)
            .collect()
    }

    fn two_tabs_for_solo() -> AppState {
        let mut st = two_tabs_of_layers();
        let mut doc_a = st.tabs[0].model.document().clone();
        doc_a.layers[1].common_mut().visibility = Visibility::Outline;
        st.tabs[0].model.set_document_for_test(doc_a);
        st
    }

    #[test]
    fn a_solo_in_one_tab_does_not_restore_onto_another() {
        let mut st = two_tabs_for_solo();
        solo(&mut st, 0);
        assert_eq!(
            shown_visibilities(&st),
            vec![Visibility::Preview, Visibility::Invisible],
            "positive control: soloing A1 hides A2"
        );
        assert!(
            !st.layers_solo_path().is_null(),
            "positive control: A holds a solo path"
        );
        st.active_tab = 1;
        assert!(st.layers_solo_path().is_null(), "B holds no solo");
        assert_eq!(
            st.layers_solo_saved(),
            serde_json::json!([]),
            "B has no saved visibilities"
        );
        solo(&mut st, 0);
        assert_eq!(
            shown_visibilities(&st),
            vec![Visibility::Preview, Visibility::Invisible, Visibility::Invisible],
            "soloing B1 hides B2 and B3 instead of restoring A2's saved visibility"
        );
    }

    #[test]
    fn a_return_to_the_tab_restores_its_solo() {
        let mut st = two_tabs_for_solo();
        solo(&mut st, 0);
        st.active_tab = 1;
        solo(&mut st, 0);
        st.active_tab = 0;
        solo(&mut st, 0);
        assert_eq!(
            shown_visibilities(&st),
            vec![Visibility::Preview, Visibility::Outline],
            "A's second Option-click restores A2's Outline visibility"
        );
    }

    #[test]
    fn a_solo_in_the_second_tab_is_that_tabs_alone() {
        use crate::panels::panel_menu::panel_menu_ctx;
        let mut st = two_tabs_for_solo();
        st.active_tab = 1;
        solo(&mut st, 0);
        assert!(
            !st.layers_solo_path().is_null(),
            "positive control: B holds a solo path"
        );
        assert!(
            !panel_menu_ctx("layers_panel_content", &st)["panel"]["solo_path"].is_null(),
            "positive control: B's panel menu scope publishes solo_path"
        );
        st.active_tab = 0;
        assert!(st.layers_solo_path().is_null(), "A holds no solo");
        assert!(
            panel_menu_ctx("layers_panel_content", &st)["panel"]["solo_path"].is_null(),
            "A's panel menu scope publishes no solo_path"
        );
    }

    #[test]
    fn new_artboard_action_appends_one() {
        let mut st = make_state_with_artboards(&["aaa00001"]);
        dispatch(&mut st, "new_artboard", serde_json::Map::new());
        let doc = st.tabs[st.active_tab].model.document();
        assert_eq!(doc.artboards.len(), 2);
        // Default name pattern: the second artboard is "Artboard 2".
        assert_eq!(doc.artboards[1].name, "Artboard 2");
        assert_ne!(doc.artboards[1].id, doc.artboards[0].id);
    }

    #[test]
    fn new_artboard_sets_rearrange_dirty() {
        let mut st = make_state_with_artboards(&["aaa00001"]);
        assert!(!st.artboards_rearrange_dirty);
        dispatch(&mut st, "new_artboard", serde_json::Map::new());
        assert!(st.artboards_rearrange_dirty);
    }

    #[test]
    fn delete_artboards_action_removes_selection() {
        let mut st = make_state_with_artboards(&["aaa", "bbb", "ccc"]);
        st.panel_selections_mut().unwrap().artboards = vec!["bbb".to_string()];
        dispatch(&mut st, "delete_artboards", serde_json::Map::new());
        let doc = st.tabs[st.active_tab].model.document();
        let ids: Vec<&str> = doc.artboards.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, vec!["aaa", "ccc"]);
        // Action clears panel-selection after delete.
        assert!(st.artboards_panel_selection().is_empty());
    }

    #[test]
    fn duplicate_artboards_action_preserves_count_plus_one() {
        let mut st = make_state_with_artboards(&["aaa"]);
        st.panel_selections_mut().unwrap().artboards = vec!["aaa".to_string()];
        dispatch(&mut st, "duplicate_artboards", serde_json::Map::new());
        let doc = st.tabs[st.active_tab].model.document();
        assert_eq!(doc.artboards.len(), 2);
        assert_eq!(doc.artboards[0].id, "aaa");
        assert_ne!(doc.artboards[1].id, "aaa");
        assert_eq!(doc.artboards[1].name, "Artboard 2");
        assert_eq!(doc.artboards[1].x, 20.0);
        assert_eq!(doc.artboards[1].y, 20.0);
    }

    #[test]
    fn move_artboard_up_action_applies_swap_rule() {
        let mut st = make_state_with_artboards(&["aaa", "bbb", "ccc"]);
        st.panel_selections_mut().unwrap().artboards = vec!["bbb".to_string()];
        dispatch(&mut st, "move_artboard_up", serde_json::Map::new());
        let ids: Vec<&str> = st
            .tabs[st.active_tab]
            .model
            .document()
            .artboards
            .iter()
            .map(|a| a.id.as_str())
            .collect();
        assert_eq!(ids, vec!["bbb", "aaa", "ccc"]);
    }

    #[test]
    fn move_artboard_up_discontiguous_1_3_5() {
        // ART-103 canonical example: selection {1, 3, 5} → [1, 3, 2, 5, 4].
        let mut st = make_state_with_artboards(&["a1", "a2", "a3", "a4", "a5"]);
        st.panel_selections_mut().unwrap().artboards = vec![
            "a1".to_string(),
            "a3".to_string(),
            "a5".to_string(),
        ];
        dispatch(&mut st, "move_artboard_up", serde_json::Map::new());
        let ids: Vec<&str> = st
            .tabs[st.active_tab]
            .model
            .document()
            .artboards
            .iter()
            .map(|a| a.id.as_str())
            .collect();
        assert_eq!(ids, vec!["a1", "a3", "a2", "a5", "a4"]);
    }

    #[test]
    fn rename_artboard_action_sets_renaming_field() {
        let mut st = make_state_with_artboards(&["aaa"]);
        st.panel_selections_mut().unwrap().artboards = vec!["aaa".to_string()];
        let mut params = serde_json::Map::new();
        params.insert(
            "artboard_id".to_string(),
            serde_json::json!("aaa"),
        );
        dispatch(&mut st, "rename_artboard", params);
        assert_eq!(st.artboards_renaming(), Some("aaa".to_string()));
    }

    #[test]
    fn confirm_artboard_rename_writes_name() {
        let mut st = make_state_with_artboards(&["aaa"]);
        st.panel_view_mut().unwrap().artboards_renaming = Some("aaa".to_string());
        let mut params = serde_json::Map::new();
        params.insert("artboard_id".to_string(), serde_json::json!("aaa"));
        params.insert("new_name".to_string(), serde_json::json!("Cover"));
        dispatch(&mut st, "confirm_artboard_rename", params);
        let doc = st.tabs[st.active_tab].model.document();
        assert_eq!(doc.artboards[0].name, "Cover");
        assert_eq!(st.artboards_renaming(), None);
    }

    #[test]
    fn reset_artboards_panel_restores_reference_point() {
        let mut st = make_state_with_artboards(&["aaa"]);
        st.panel_selections_mut().unwrap().artboards = vec!["aaa".to_string()];
        st.artboards_reference_point = "top_left".to_string();
        dispatch(&mut st, "reset_artboards_panel", serde_json::Map::new());
        assert_eq!(st.artboards_reference_point, "center");
        assert!(st.artboards_panel_selection().is_empty());
    }

    #[test]
    fn move_artboards_up_helper_canonical_example() {
        // Unit-test the pure helper too.
        let mut abs = vec![
            Artboard::default_with_id("a1".into()),
            Artboard::default_with_id("a2".into()),
            Artboard::default_with_id("a3".into()),
            Artboard::default_with_id("a4".into()),
            Artboard::default_with_id("a5".into()),
        ];
        let selected = vec!["a1".into(), "a3".into(), "a5".into()];
        let changed = crate::document::op_apply::move_artboards_up_in_place(&mut abs, &selected);
        assert!(changed);
        let ids: Vec<&str> = abs.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, vec!["a1", "a3", "a2", "a5", "a4"]);
    }

    /// The create-path field application (formerly `apply_artboard_override`,
    /// moved to op_apply.rs as `apply_artboard_field_in_place`, OP_LOG.md §9
    /// Phase P3). Exercised here through the public `apply_create_artboard` Model
    /// helper: the RESOLVED `fields` literals coerce onto the appended artboard.
    #[test]
    fn apply_create_artboard_applies_all_fields() {
        let doc = crate::document::document::Document::default();
        let mut model = crate::document::model::Model::new(doc, None);
        let fields = serde_json::json!({
            "name": "Cover",
            "x": 100.0,
            "y": 200.0,
            "width": 400.0,
            "fill": "#ff0000",
            "show_center_mark": true,
        });
        crate::document::op_apply::apply_create_artboard(&mut model, "aaa", &fields);
        let ab = model.document().artboards.iter()
            .find(|a| a.id == "aaa").expect("the created artboard");
        assert_eq!(ab.name, "Cover");
        assert_eq!(ab.x, 100.0);
        assert_eq!(ab.y, 200.0);
        assert_eq!(ab.width, 400.0);
        assert_eq!(ab.fill, ArtboardFill::Color("#ff0000".into()));
        assert!(ab.show_center_mark);
    }

    // ─────────────────────────────────────────────────────────────
    // Artboard Options Dialogue — expression-evaluator integration
    // (ARTBOARDS.md §Artboard Options Dialogue)
    // ─────────────────────────────────────────────────────────────
    //
    // The Dioxus open_dialog path needs a Signal and can't be unit-
    // tested here. These tests exercise the two pieces that matter
    // independently:
    //   1. anchor_offset_x / anchor_offset_y builtins produce the
    //      right numbers for all 9 anchor positions.
    //   2. DialogState computed-property get/set with an outer
    //      scope round-trips through the reference-point transform
    //      without mutating the stored top-left.

    #[test]
    fn anchor_offset_x_center_half_width() {
        let ctx = serde_json::json!({});
        let v = super::super::expr::eval("anchor_offset_x('center', 612)", &ctx);
        assert_eq!(v, super::super::expr_types::Value::Number(306.0));
    }

    #[test]
    fn anchor_offset_x_top_left_zero() {
        let ctx = serde_json::json!({});
        let v = super::super::expr::eval("anchor_offset_x('top_left', 612)", &ctx);
        assert_eq!(v, super::super::expr_types::Value::Number(0.0));
    }

    #[test]
    fn anchor_offset_x_bottom_right_full_size() {
        let ctx = serde_json::json!({});
        let v = super::super::expr::eval("anchor_offset_x('bottom_right', 612)", &ctx);
        assert_eq!(v, super::super::expr_types::Value::Number(612.0));
    }

    #[test]
    fn anchor_offset_y_center_half_height() {
        let ctx = serde_json::json!({});
        let v = super::super::expr::eval("anchor_offset_y('center', 792)", &ctx);
        assert_eq!(v, super::super::expr_types::Value::Number(396.0));
    }

    #[test]
    fn dialog_computed_prop_x_rp_center() {
        // ART-199 in ARTBOARDS_TESTS.md: with reference_point=center
        // on a default 612×792 artboard at origin, the Dialogue's
        // X field reads 306 (= 0 + width/2).
        use super::super::dialog_view::DialogState;
        use std::collections::HashMap;

        let mut state = HashMap::new();
        state.insert("x_stored".to_string(), serde_json::json!(0));
        state.insert("y_stored".to_string(), serde_json::json!(0));
        state.insert("width".to_string(), serde_json::json!(612));
        state.insert("height".to_string(), serde_json::json!(792));

        let mut props = HashMap::new();
        props.insert(
            "x_rp".to_string(),
            serde_json::json!({
                "get": "x_stored + anchor_offset_x(panel.reference_point, width)",
            }),
        );
        props.insert(
            "y_rp".to_string(),
            serde_json::json!({
                "get": "y_stored + anchor_offset_y(panel.reference_point, height)",
            }),
        );

        let ds = DialogState {
            id: "test".to_string(),
            state,
            params: HashMap::new(),
            anchor: None,
            props,
            parent: None,
            result_to: None,
        };

        let outer = serde_json::json!({
            "panel": { "reference_point": "center" },
        });

        let x_rp = ds.get_value_with_outer("x_rp", Some(&outer));
        let y_rp = ds.get_value_with_outer("y_rp", Some(&outer));
        // value_to_json normalizes whole f64 to i64 — compare ints.
        assert_eq!(x_rp, serde_json::json!(306));
        assert_eq!(y_rp, serde_json::json!(396));
    }

    #[test]
    fn dialog_computed_prop_x_rp_top_left_shows_raw() {
        use super::super::dialog_view::DialogState;
        use std::collections::HashMap;

        let mut state = HashMap::new();
        state.insert("x_stored".to_string(), serde_json::json!(100));
        state.insert("y_stored".to_string(), serde_json::json!(200));
        state.insert("width".to_string(), serde_json::json!(612));
        state.insert("height".to_string(), serde_json::json!(792));

        let mut props = HashMap::new();
        props.insert(
            "x_rp".to_string(),
            serde_json::json!({
                "get": "x_stored + anchor_offset_x(panel.reference_point, width)",
            }),
        );

        let ds = DialogState {
            id: "test".to_string(),
            state,
            params: HashMap::new(),
            anchor: None,
            props,
            parent: None,
            result_to: None,
        };

        let outer = serde_json::json!({
            "panel": { "reference_point": "top_left" },
        });
        let x_rp = ds.get_value_with_outer("x_rp", Some(&outer));
        // top_left anchor: displayed X equals stored x (100).
        assert_eq!(x_rp, serde_json::json!(100));
    }

    #[test]
    fn dialog_computed_prop_set_x_rp_writes_top_left() {
        use super::super::dialog_view::DialogState;
        use std::collections::HashMap;

        let mut state = HashMap::new();
        state.insert("x_stored".to_string(), serde_json::json!(0));
        state.insert("width".to_string(), serde_json::json!(612));

        let mut props = HashMap::new();
        props.insert(
            "x_rp".to_string(),
            serde_json::json!({
                "get": "x_stored + anchor_offset_x(panel.reference_point, width)",
                "set": "fun new -> x_stored <- new - anchor_offset_x(panel.reference_point, width)",
            }),
        );

        let mut ds = DialogState {
            id: "test".to_string(),
            state,
            params: HashMap::new(),
            anchor: None,
            props,
            parent: None,
            result_to: None,
        };

        let outer = serde_json::json!({
            "panel": { "reference_point": "center" },
        });
        // User types X=406 with center anchor on a 612-wide artboard.
        // Stored top-left should become 406 - 306 = 100.
        ds.set_value_with_outer(
            "x_rp",
            serde_json::json!(406.0),
            Some(&outer),
        );
        assert_eq!(
            ds.state.get("x_stored"),
            Some(&serde_json::json!(100))
        );
    }

    /// `close_tab` asks `active_document.is_modified` and passes
    /// `active_document.filename` to Save Changes, so the view publishes the
    /// document's save state as the menu context does: the name the tab shows,
    /// and whether it has been saved. Mirrors Swift
    /// `activeDocumentViewPublishesTheSaveState`.
    #[test]
    fn the_active_document_view_publishes_the_save_state() {
        let mut st = make_state_with_artboards(&["aaa00001"]);
        let untitled = super::build_active_document_view(&st);
        assert!(untitled["filename"].as_str().is_some_and(|f| f.starts_with("Untitled-")), "{}", untitled["filename"]);
        assert_eq!(untitled["has_filename"], serde_json::json!(false));
        assert_eq!(untitled["is_modified"], serde_json::json!(false));
        st.tabs[st.active_tab].model.filename = "drawing.svg".to_string();
        let named = super::build_active_document_view(&st);
        assert_eq!(named["filename"], serde_json::json!("drawing.svg"));
        assert_eq!(named["has_filename"], serde_json::json!(true));
        st.tabs.clear();
        let none = super::build_active_document_view(&st);
        assert_eq!(none["filename"], serde_json::json!(""));
        assert_eq!(none["has_filename"], serde_json::json!(false));
        assert_eq!(none["is_modified"], serde_json::json!(false));
    }

    /// `quit` asks `active_document.any_modified`: whether ANY open tab has
    /// unsaved changes, so an edited tab that is not the active one counts.
    #[test]
    fn any_modified_counts_every_tab_not_only_the_active_one() {
        let mut st = AppState::new();
        while st.tabs.len() < 2 {
            st.add_tab(crate::workspace::app_state::TabState::new());
        }
        st.active_tab = 0;
        let view = |st: &AppState| super::build_active_document_view(st);
        assert_eq!(view(&st)["any_modified"], serde_json::json!(false), "nothing edited");
        st.tabs[1].model.with_txn(|m| m.set_document(crate::document::document::Document::default()));
        assert_eq!(view(&st)["is_modified"], serde_json::json!(false), "the control: the active tab is clean");
        assert_eq!(view(&st)["any_modified"], serde_json::json!(true), "tab 1 is edited");
        st.tabs.clear();
        assert_eq!(view(&st)["any_modified"], serde_json::json!(false), "no document");
    }

    #[test]
    fn build_dialog_outer_scope_has_panel_and_active_document() {
        let mut st = make_state_with_artboards(&["aaa00001"]);
        st.artboards_reference_point = "top_left".to_string();
        st.panel_selections_mut().unwrap().artboards = vec!["aaa00001".to_string()];
        let outer = super::build_dialog_outer_scope(&st);
        assert_eq!(
            outer["panel"]["reference_point"],
            serde_json::json!("top_left")
        );
        let ids = outer["active_document"]["artboards_panel_selection_ids"]
            .as_array()
            .unwrap();
        assert_eq!(ids.len(), 1);
        assert_eq!(ids[0], serde_json::json!("aaa00001"));
        assert_eq!(
            outer["active_document"]["artboards_count"],
            serde_json::json!(1)
        );
    }

    // ── set_opacity_field (Phase 1.5 wiring) ─────────────────

    #[test]
    fn set_opacity_field_blend_mode_accepts_snake_case_id() {
        use crate::geometry::element::BlendMode;
        let mut op = crate::workspace::app_state::OpacityPanelState::default();
        super::set_opacity_field(&mut op, "blend_mode", &serde_json::json!("multiply"));
        assert_eq!(op.blend_mode, BlendMode::Multiply);
        super::set_opacity_field(&mut op, "blend_mode", &serde_json::json!("color_burn"));
        assert_eq!(op.blend_mode, BlendMode::ColorBurn);
        super::set_opacity_field(&mut op, "blend_mode", &serde_json::json!("luminosity"));
        assert_eq!(op.blend_mode, BlendMode::Luminosity);
    }

    #[test]
    fn set_opacity_field_blend_mode_ignores_unknown_value() {
        use crate::geometry::element::BlendMode;
        let mut op = crate::workspace::app_state::OpacityPanelState::default();
        op.blend_mode = BlendMode::Multiply;
        super::set_opacity_field(&mut op, "blend_mode", &serde_json::json!("not_a_mode"));
        // Ignored — field keeps its prior value.
        assert_eq!(op.blend_mode, BlendMode::Multiply);
    }

    #[test]
    fn set_opacity_field_opacity_clamps_to_0_100() {
        let mut op = crate::workspace::app_state::OpacityPanelState::default();
        super::set_opacity_field(&mut op, "opacity", &serde_json::json!(42.0));
        assert_eq!(op.opacity, 42.0);
        super::set_opacity_field(&mut op, "opacity", &serde_json::json!(150.0));
        assert_eq!(op.opacity, 100.0);
        super::set_opacity_field(&mut op, "opacity", &serde_json::json!(-5.0));
        assert_eq!(op.opacity, 0.0);
    }

    #[test]
    fn set_opacity_field_bool_toggles_flow_through() {
        let mut op = crate::workspace::app_state::OpacityPanelState::default();
        super::set_opacity_field(&mut op, "thumbnails_hidden", &serde_json::json!(true));
        assert!(op.thumbnails_hidden);
        super::set_opacity_field(&mut op, "options_shown", &serde_json::json!(true));
        assert!(op.options_shown);
        super::set_opacity_field(&mut op, "new_masks_clipping", &serde_json::json!(false));
        assert!(!op.new_masks_clipping);
        super::set_opacity_field(&mut op, "new_masks_inverted", &serde_json::json!(true));
        assert!(op.new_masks_inverted);
    }

    #[test]
    fn set_opacity_field_unknown_key_is_noop() {
        use crate::geometry::element::BlendMode;
        let mut op = crate::workspace::app_state::OpacityPanelState::default();
        super::set_opacity_field(&mut op, "nonexistent", &serde_json::json!("anything"));
        // Defaults are preserved.
        assert_eq!(op.blend_mode, BlendMode::Normal);
        assert_eq!(op.opacity, 100.0);
        assert!(!op.thumbnails_hidden);
        assert!(op.new_masks_clipping);
    }

    // ---- Toolbar dblclick → active tool's options (3-path lookup) ----

    #[test]
    fn tool_options_dest_panel_for_magic_wand() {
        // magic_wand declares tool_options_panel: magic_wand.
        assert_eq!(
            super::tool_options_dest_for_yaml_id("magic_wand"),
            Some(super::ToolOptionsDest::Panel("magic_wand".to_string()))
        );
    }

    #[test]
    fn tool_options_dest_action_for_hand_and_zoom() {
        assert_eq!(
            super::tool_options_dest_for_yaml_id("hand"),
            Some(super::ToolOptionsDest::Action("fit_active_artboard".to_string()))
        );
        assert_eq!(
            super::tool_options_dest_for_yaml_id("zoom"),
            Some(super::ToolOptionsDest::Action("zoom_to_actual_size".to_string()))
        );
    }

    #[test]
    fn tool_options_dest_dialog_for_dialog_tools() {
        // Every tool the prompt lists as a tool_options_dialog tool.
        for (yaml_id, dlg) in [
            ("paintbrush", "paintbrush_tool_options"),
            ("blob_brush", "blob_brush_tool_options"),
            ("scale", "scale_options"),
            ("rotate", "rotate_options"),
            ("shear", "shear_options"),
            ("eyedropper", "eyedropper_tool_options"),
        ] {
            assert_eq!(
                super::tool_options_dest_for_yaml_id(yaml_id),
                Some(super::ToolOptionsDest::Dialog(dlg.to_string())),
                "tool {yaml_id} should resolve to dialog {dlg}"
            );
        }
    }

    #[test]
    fn tool_options_dest_none_for_tool_without_options() {
        // Selection declares no tool_options_* → dblclick is a no-op.
        assert_eq!(super::tool_options_dest_for_yaml_id("selection"), None);
        // Unknown id → None as well.
        assert_eq!(super::tool_options_dest_for_yaml_id("not_a_tool"), None);
    }

    #[test]
    fn tool_options_dest_lookup_is_bundle_driven() {
        // The lookup is built from the bundle, not a hardcoded table:
        // iterate every tool the bundle declares and confirm the
        // resolved destination matches that entry's fields in the
        // documented priority order (panel > action > dialog).
        let ws = super::super::workspace::Workspace::load().unwrap();
        let tools = ws
            .data()
            .get("tools")
            .and_then(|t| t.as_object())
            .expect("bundle has a tools map");
        // The bundle must actually declare some options-bearing tools,
        // otherwise this test would vacuously pass.
        let mut saw_some = false;
        for (yaml_id, tool) in tools {
            let dest = super::tool_options_dest_for_yaml_id(yaml_id);
            let panel = tool.get("tool_options_panel").and_then(|v| v.as_str());
            let action = tool.get("tool_options_action").and_then(|v| v.as_str());
            let dialog = tool.get("tool_options_dialog").and_then(|v| v.as_str());
            let expected = if let Some(p) = panel {
                Some(super::ToolOptionsDest::Panel(p.to_string()))
            } else if let Some(a) = action {
                Some(super::ToolOptionsDest::Action(a.to_string()))
            } else if let Some(d) = dialog {
                Some(super::ToolOptionsDest::Dialog(d.to_string()))
            } else {
                None
            };
            if expected.is_some() {
                saw_some = true;
            }
            assert_eq!(dest, expected, "tool {yaml_id}: lookup must match bundle");
        }
        assert!(saw_some, "bundle should declare at least one options-bearing tool");
    }

    #[test]
    fn panel_id_to_kind_maps_magic_wand() {
        assert_eq!(super::panel_id_to_kind("magic_wand"), Some(PanelKind::MagicWand));
        assert_eq!(super::panel_id_to_kind("unknown_panel"), None);
    }

    #[test]
    fn panel_id_to_kind_resolves_every_tool_options_panel_and_spec_panel() {
        use crate::workspace::layout_apply::panel_kind_str;
        let ws = super::super::workspace::Workspace::load().expect("workspace bundle loads");
        let tools = ws
            .data()
            .get("tools")
            .and_then(|t| t.as_object())
            .expect("bundle has tools map");
        let mut tool_panels = Vec::new();
        for (yaml_id, tool) in tools {
            if let Some(panel_id) = tool
                .get("tool_options_panel")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                assert_eq!(
                    super::tool_options_dest_for_yaml_id(yaml_id),
                    Some(super::ToolOptionsDest::Panel(panel_id.to_string())),
                    "tool {yaml_id} should resolve to panel {panel_id}"
                );
                let kind = super::panel_id_to_kind(panel_id).unwrap_or_else(|| {
                    panic!(
                        "tool {yaml_id} declares tool_options_panel {panel_id:?}, \
                         but panel_id_to_kind returned None"
                    )
                });
                assert_eq!(panel_kind_str(kind), panel_id);
                tool_panels.push(panel_id.to_string());
            }
        }
        assert!(tool_panels.iter().any(|p| p == "magic_wand"));
        assert!(tool_panels.iter().any(|p| p == "gradient"));

        let panels = ws.panels().as_object().expect("bundle has panels map");
        let mut spec_count = 0usize;
        for content_id in panels.keys() {
            let short = content_id
                .strip_suffix("_panel_content")
                .unwrap_or_else(|| panic!("unexpected panel key {content_id:?}"));
            let kind = super::panel_id_to_kind(short).unwrap_or_else(|| {
                panic!("spec panel {short:?} (from {content_id:?}) returned None")
            });
            assert_eq!(panel_kind_str(kind), short);
            spec_count += 1;
        }
        assert!(spec_count >= 16, "expected at least 16 spec panels, got {spec_count}");

        assert_eq!(super::panel_id_to_kind("unknown_panel"), None);
        assert_eq!(super::panel_id_to_kind(""), None);
        assert_eq!(super::panel_id_to_kind("layers_panel_content"), None);
    }

    #[test]
    fn is_toolbar_tool_slot_true_only_for_select_tool_buttons() {
        // Toolbar slot: behavior has action: select_tool.
        let slot = serde_json::json!({
            "type": "icon_button",
            "behavior": [{ "event": "click", "action": "select_tool",
                           "params": { "tool": "selection" } }]
        });
        assert!(super::is_toolbar_tool_slot(&slot));

        // Long-press flyout item: sets active_tool + close_dialog, but
        // NO select_tool action → must NOT get the dblclick.
        let flyout = serde_json::json!({
            "type": "icon_button",
            "behavior": [{ "event": "click", "effects": [
                { "set": { "active_tool": "paintbrush" } },
                { "close_dialog": null }
            ] }]
        });
        assert!(!super::is_toolbar_tool_slot(&flyout));

        // Panel op_* button: a plain action, not select_tool.
        let op_btn = serde_json::json!({
            "type": "icon_button",
            "behavior": [{ "event": "click", "action": "op_make_mask" }]
        });
        assert!(!super::is_toolbar_tool_slot(&op_btn));

        // No behavior at all.
        let bare = serde_json::json!({ "type": "icon_button" });
        assert!(!super::is_toolbar_tool_slot(&bare));
    }

    // ─────────────────────────────────────────────────────────────
    // BRUSHDEAD — declared pointer behaviors must not be silently dropped
    // ─────────────────────────────────────────────────────────────
    //
    // The live bug: clicking a Brushes-panel brush tile did NOTHING —
    // no apply, no state change, not even the tile's own selected-outline
    // cue. The tile is a `type: container` carrying `behavior: [click,
    // double_click]`, but `render_container` built a plain `<div>` with no
    // onclick/ondoubleclick, so the declared behavior never reached the
    // dispatcher. That is finding-#26 disease: a widget-type render arm
    // that silently drops declared behaviors.
    //
    // AUTHORITATIVE CONTRACT. `wires_pointer_click` lists every widget
    // `type` whose render arm attaches a pointer (onclick / ondoubleclick)
    // handler built from the element's declared `behavior` list. Grep
    // contract: each type here has an `onclick:` (and, where it also takes
    // double_click, an `ondoubleclick:`) in its `render_*` arm above,
    // sourced from `build_click_handler` / `build_dblclick_handler` (or,
    // for the native tree widget, its own pointer wiring). If you give a
    // NEW widget type a click behavior in the YAML, you MUST both add its
    // `onclick` in the render arm and register it here — otherwise
    // `every_click_bearing_widget_type_is_pointer_wired` fails.
    //
    // Scope: this pin guards the demonstrated defect class —
    // click-family pointer behaviors (`click` / `double_click` /
    // `click_and_wait`). change/commit/input behaviors are wired through
    // each input arm's own native onchange/oninput closures, and
    // drag/toggle through the drag subsystem; those are out of scope here.
    fn wires_pointer_click(widget_type: &str) -> bool {
        matches!(
            widget_type,
            "container" | "row" | "col"   // render_container
                | "icon_button"           // render_icon_button
                | "color_swatch"          // render_color_swatch
                | "gradient_tile"         // render_gradient_tile
                | "gradient_slider"       // render_gradient_slider
                | "text"                  // render_text
                | "button"                // render_button
                | "toggle" | "checkbox"   // render_toggle
                | "tree_view"             // render_tree_view (native)
                | "placeholder"           // render_placeholder (row 169 slice 3)
        )
    }

    /// Collect `(widget_type, event)` for every node in `node` whose
    /// `behavior[]` declares a click-family pointer event.
    fn collect_click_bearing(node: &serde_json::Value, out: &mut Vec<(String, String)>) {
        match node {
            serde_json::Value::Object(map) => {
                if let (Some(t), Some(behaviors)) = (
                    map.get("type").and_then(|t| t.as_str()),
                    map.get("behavior").and_then(|b| b.as_array()),
                ) {
                    for b in behaviors {
                        let ev = b.get("event").and_then(|e| e.as_str()).unwrap_or("click");
                        if matches!(ev, "click" | "double_click" | "click_and_wait") {
                            out.push((t.to_string(), ev.to_string()));
                        }
                    }
                }
                for v in map.values() {
                    collect_click_bearing(v, out);
                }
            }
            serde_json::Value::Array(items) => {
                for v in items {
                    collect_click_bearing(v, out);
                }
            }
            _ => {}
        }
    }

    // COMPLETENESS PIN. Walk the COMPILED bundle (workspace.json) and
    // assert that every widget type carrying a click-family behavior maps
    // to a render arm that wires a pointer handler. This is the guard
    // against the whole class: if a render arm silently drops declared
    // pointer behaviors (as render_container did), any bundle widget of
    // that type is dead — and this test names it.
    #[test]
    fn every_click_bearing_widget_type_is_pointer_wired() {
        let ws = super::super::workspace::Workspace::load().expect("bundle loads");
        let mut found = Vec::new();
        collect_click_bearing(ws.data(), &mut found);

        // Sanity: the bundle actually carries click behaviors (guards
        // against a walker that silently finds nothing).
        assert!(
            !found.is_empty(),
            "bundle should declare click-family behaviors on widgets"
        );

        let mut unwired: Vec<(String, String)> = found
            .iter()
            .filter(|(t, _)| !wires_pointer_click(t))
            .cloned()
            .collect();
        unwired.sort();
        unwired.dedup();
        assert!(
            unwired.is_empty(),
            "widget types carry a click/double_click behavior in the bundle \
             but their render arm attaches no pointer handler (silently dead \
             clicks — the BRUSHDEAD disease): {unwired:?}"
        );

        // The container fix specifically must be represented: the bundle
        // DOES ship a click-bearing container (the brush tile), so this
        // must be a live case, not a hypothetical.
        assert!(
            found.iter().any(|(t, _)| t == "container"),
            "expected a click-bearing container in the bundle (the brush tile)"
        );
    }

    /// Walk the bundle for the first node with `id == want` (ids may carry
    /// `{{...}}` templating, so match on the literal template form): the
    /// production walk, `node_with_id`.
    fn find_by_id<'a>(node: &'a serde_json::Value, want: &str) -> Option<&'a serde_json::Value> {
        node_with_id(node, want)
    }

    // BRUSHES-SPECIFIC PIN. The brush tile must be a container that
    // declares BOTH a click behavior (select + set stroke_brush + apply)
    // and a double_click behavior (open options), and `render_container`
    // must treat that shape as interactive. `has_pointer_behavior` is the
    // exact predicate render_container gates its interactive branch on, so
    // asserting it here locks the wiring decision for the tile.
    #[test]
    fn brush_tile_container_is_interactive() {
        let ws = super::super::workspace::Workspace::load().expect("bundle loads");
        let tile = find_by_id(ws.data(), "bp_tile_{{lib.id}}_{{brush.slug}}")
            .expect("brush tile present in compiled bundle");

        assert_eq!(
            tile.get("type").and_then(|t| t.as_str()),
            Some("container"),
            "brush tile is a container"
        );

        let events: Vec<&str> = tile
            .get("behavior")
            .and_then(|b| b.as_array())
            .expect("tile declares behaviors")
            .iter()
            .filter_map(|b| b.get("event").and_then(|e| e.as_str()))
            .collect();
        assert!(events.contains(&"click"), "tile declares a click behavior");
        assert!(
            events.contains(&"double_click"),
            "tile declares a double_click behavior"
        );

        // The render arm's own interactivity gate must fire for this node.
        assert!(
            super::has_pointer_behavior(tile),
            "render_container must classify the brush tile as interactive"
        );
        // And the tile's type must be pointer-wired per the contract.
        assert!(wires_pointer_click("container"));
    }

    // ── The Layers type filter takes the declared pick (the bank's §1.3) ──
    //
    // The menu mutated `layers_type_filter` natively and the declared route
    // never ran here: this renderer hosted no `list_toggle`, so
    // `toggle_layers_type_filter` would have done nothing. These drive the
    // SHIPPED widget through `run_pick_behavior`, the route the menu takes.

    fn filter_after(picks: &[(&str, bool)], initial: &[&str]) -> Vec<String> {
        let ws = crate::interpreter::workspace::Workspace::load().expect("bundle");
        let panel = ws.panel("layers_panel_content").expect("layers");
        let el = find_by_id(&panel["content"], "lp_filter_button").expect("lp_filter_button").clone();
        let mut st = AppState::new();
        st.layers_type_filter = initial.iter().map(|s| s.to_string()).collect();
        for (value, alt) in picks {
            let ctx = serde_json::json!({"panel": {"type_filter":
                st.layers_type_filter.iter().cloned().collect::<Vec<_>>()}});
            assert!(super::run_pick_behavior(&el, value, *alt, &ctx, &mut st), "{value} alt={alt} was refused");
        }
        let mut out: Vec<String> = st.layers_type_filter.iter().cloned().collect();
        out.sort();
        out
    }

    #[test]
    fn the_layers_filter_pick_runs_the_declared_behaviors() {
        assert_eq!(filter_after(&[("circle", false)], &["path"]), vec!["circle", "path"], "a plain pick adds");
        assert_eq!(filter_after(&[("path", false)], &["path", "text"]), vec!["text"], "and removes");
        assert_eq!(filter_after(&[("text", true)], &["path", "circle"]), vec!["text"], "Alt solos");
        assert_eq!(filter_after(&[("text", true), ("text", true)], &["path"]), Vec::<String>::new(),
                   "a second Alt on the soloed type restores everything");
        assert_eq!(filter_after(&[("__all__", false)], &["path", "circle"]), Vec::<String>::new(),
                   "All runs its own action");
    }

    /// The "All" row's tick is the declared rule (WIDGET_EVENTS.md, "Showing
    /// an item's check"): a dry run of its own action against this app's
    /// filter. Driven after real picks, so the tick follows the store.
    #[test]
    fn the_layers_all_tick_is_the_declared_in_force_rule() {
        let ws = crate::interpreter::workspace::Workspace::load().expect("bundle");
        let panel = ws.panel("layers_panel_content").expect("layers");
        let el = find_by_id(&panel["content"], "lp_filter_button").expect("lp_filter_button").clone();
        let mut st = AppState::new();
        let all = |st: &AppState| super::layers_filter_item_in_force(&el, "__all__", &serde_json::json!({}), st);
        assert!(all(&st), "nothing checked: All is in force");
        let ctx = serde_json::json!({});
        assert!(super::run_pick_behavior(&el, "path", false, &ctx, &mut st));
        assert!(!all(&st), "a type checked: running All would change the filter");
        assert!(super::run_pick_behavior(&el, "__all__", false, &ctx, &mut st));
        assert!(all(&st), "All ran: in force again");
        // A toggle row is not an action: the rule does not answer it.
        assert!(!super::layers_filter_item_in_force(&el, "path", &ctx, &st));
    }

    /// STATUS-jas row 146: the web Layers tree draws a layer's STORED colour
    /// (#962), and keeps the nine-colour index cycle only for a layer that has
    /// none. Before, every top-level layer drew `LAYER_COLORS[i % 9]`, so a
    /// stored colour was drawn as a different one. `#ff8000` is no preset, so
    /// no index can produce it by accident.
    #[test]
    fn the_web_tree_draws_a_stored_layer_colour_and_cycles_only_without_one() {
        use crate::geometry::element::{GroupElem, LayerElem};
        use std::rc::Rc;
        let rect = || Rc::new(Element::Group(GroupElem::default()));
        let layers = vec![
            Element::Layer(LayerElem { children: vec![rect()], color: Some("#ff8000".into()), ..Default::default() }),
            Element::Layer(LayerElem { children: vec![rect()], ..Default::default() }),
        ];
        let empty = TreeHashSet::new();
        let rows = tree_flatten_layers(&layers, &empty, &empty, &[], &None);
        let colour = |path: &[usize]| rows.iter().find(|r| r.path == path)
            .unwrap_or_else(|| panic!("no row {path:?}")).layer_color.clone();
        assert_eq!(colour(&[0]), "#ff8000", "the stored colour wins");
        assert_eq!(colour(&[0, 0]), "#ff8000", "and its contents carry it");
        assert_eq!(colour(&[1]), LAYER_COLORS[1], "a layer with none keeps its index colour");
        assert_eq!(colour(&[1, 0]), LAYER_COLORS[1]);
    }

    /// The web route's `list_toggle` takes the keyed form too (the
    /// brush-library design, A.1): a library already open is CLOSED even
    /// though its `collapsed` differs from `insert`, and an absent one opens
    /// expanded. Driven through `run_yaml_effects` with the Brushes panel as
    /// the menu's panel, the route the panel menu takes; read back through
    /// `panel_menu_ctx`, what the menu's next expression reads.
    #[test]
    fn the_web_route_toggles_a_keyed_library_in_both_directions() {
        let mut st = AppState::new();
        st.menu_panel = Some("brushes_panel_content".to_string());
        let open = |st: &AppState| crate::panels::panel_menu::panel_menu_ctx("brushes_panel_content", st)
            ["panel"]["open_libraries"].clone();
        let before = open(&st);
        let first = before.as_array().and_then(|a| a.first()).and_then(|o| o["id"].as_str())
            .expect("the Brushes panel opens with a library").to_string();
        let toggle = |lib: &str| serde_json::json!({"list_toggle": {"target": "panel.open_libraries",
            "value": format!("\"{lib}\""), "key": "id", "insert": {"collapsed": false}}});
        // Collapse the open one first, so `collapsed` differs from `insert`.
        let mut collapsed = before.clone();
        collapsed[0]["collapsed"] = serde_json::json!(true);
        let mut sps = serde_json::Map::new();
        sps.insert("panel".into(), serde_json::json!("brushes_panel_content"));
        sps.insert("key".into(), serde_json::json!("open_libraries"));
        sps.insert("value".into(), collapsed);
        apply_set_panel_state_with_ctx(&sps, &mut st, None);
        run_yaml_effects(&[toggle(&first)], &serde_json::json!({}), &mut st);
        assert!(!open(&st).as_array().unwrap().iter().any(|o| o["id"] == first.as_str()),
                "a collapsed open library closes: {}", open(&st));
        run_yaml_effects(&[toggle(&first)], &serde_json::json!({}), &mut st);
        assert!(open(&st).as_array().unwrap().iter()
                    .any(|o| o["id"] == first.as_str() && o["collapsed"] == false),
                "and reopens expanded: {}", open(&st));
    }

    // ── Brush-library edits run in the web app (BRUSH_LIBRARY_UNDO.md) ──
    //
    // The web runner handed only `doc.*` keys to the shared runner, so every
    // `brush.*` library edit was dropped. These drive the web runner with the
    // library named as a LITERAL, so they test the routing and not the scope.

    fn brush_lib(names: &[&str]) -> serde_json::Value {
        let brushes: Vec<serde_json::Value> = names.iter()
            .map(|n| serde_json::json!({"name": n, "slug": n, "type": "calligraphic"})).collect();
        serde_json::json!({"lib": {"name": "Lib", "brushes": brushes}})
    }

    fn brush_names(st: &AppState) -> Vec<String> {
        st.brush_libraries["lib"]["brushes"].as_array().expect("brushes").iter()
            .map(|b| b["name"].as_str().unwrap_or("").to_string()).collect()
    }

    fn brushes_panel_key(st: &AppState, key: &str) -> serde_json::Value {
        st.panel_state.get("brushes_panel_content").and_then(|m| m.get(key)).cloned()
            .unwrap_or(serde_json::Value::Null)
    }

    /// The Delete Brush BODY button, driven the way a click drives it: the
    /// panel body's own context (`panel_body_eval_ctx_for`, the builder the dock
    /// renders with), the button's behaviors resolved from the bundle, then the
    /// click loop. Until 2026-09-26 this path sat inside a render closure and no
    /// test reached it; only the menu path and the runner were driven (#257).
    #[test]
    fn the_delete_brush_body_button_deletes_the_selection() {
        let mut st = AppState::new();
        st.brush_libraries = brush_lib(&["a", "b", "c"]);
        let sel = st.panel_state.entry("brushes_panel_content".into()).or_default();
        sel.insert("selected_library".into(), serde_json::json!("lib"));
        sel.insert("selected_brushes".into(), serde_json::json!(["b"]));

        let ctx = crate::workspace::dock_panel::panel_body_eval_ctx_for(&st, "brushes_panel_content")
            .expect("the body context");
        fn find<'a>(node: &'a serde_json::Value, id: &str) -> Option<&'a serde_json::Value> {
            match node {
                serde_json::Value::Object(m) if m.get("id").and_then(|v| v.as_str()) == Some(id) => Some(node),
                serde_json::Value::Object(m) => m.values().find_map(|v| find(v, id)),
                serde_json::Value::Array(a) => a.iter().find_map(|v| find(v, id)),
                _ => None,
            }
        }
        let ws = crate::interpreter::workspace::Workspace::load().expect("bundle");
        let button = find(ws.panel("brushes_panel_content").expect("brushes"), "bp_delete_brush_btn")
            .expect("the Delete Brush button");
        let disabled = button["bind"]["disabled"].as_str().expect("a disabled bind");
        assert!(!expr::eval(disabled, &ctx).to_bool(), "the button is enabled with a brush selected");

        let actions = super::resolve_click_behaviors(button, &ctx, "click");
        assert_eq!(actions.len(), 1, "one click behavior");
        super::run_click_behaviors(&actions, &ctx, &mut st);
        assert_eq!(brush_names(&st), vec!["a", "c"]);
    }

    // ── The Opacity mask column runs its YAML on the web (row 169 slice 1b) ──
    //
    // Make Mask and the link indicator had NATIVE web intercepts that ran the
    // Controller directly and never read the `doc.op` behaviors the YAML
    // declares (the ones Windows and the engine run). These drive the
    // declared behaviors through the web's own click loop, with the panel
    // body's real context, and pin that the intercepts are gone.

    fn opacity_web_state(clipping: bool) -> AppState {
        let svg = include_str!("../../../test_fixtures/svg/rect_with_stroke.svg");
        let mut st = AppState::new();
        st.add_tab(crate::workspace::app_state::TabState::new());
        st.tabs[st.active_tab].model = crate::document::model::Model::new(
            crate::geometry::svg::svg_to_document(svg), None);
        crate::document::controller::Controller::select_all(&mut st.tabs[st.active_tab].model);
        st.opacity_panel.new_masks_clipping = clipping;
        st
    }

    fn opacity_click(st: &mut AppState, widget: &str) {
        fn find<'a>(node: &'a serde_json::Value, id: &str) -> Option<&'a serde_json::Value> {
            match node {
                serde_json::Value::Object(m) if m.get("id").and_then(|v| v.as_str()) == Some(id) => Some(node),
                serde_json::Value::Object(m) => m.values().find_map(|v| find(v, id)),
                serde_json::Value::Array(a) => a.iter().find_map(|v| find(v, id)),
                _ => None,
            }
        }
        let ctx = crate::workspace::dock_panel::panel_body_eval_ctx_for(st, "opacity_panel_content")
            .expect("the Opacity body context");
        let ws = crate::interpreter::workspace::Workspace::load().expect("bundle");
        let el = find(ws.panel("opacity_panel_content").expect("opacity"), widget).expect(widget).clone();
        // A boolean kind's press runs with `event.value` the new checked state,
        // as `render_toggle` builds its handler.
        let ctx = if super::is_boolean_kind(&el) {
            let checked = el["bind"]["checked"].as_str().expect("a checked bind");
            super::boolean_press_ctx(&ctx, expr::eval(checked, &ctx).to_bool())
        } else {
            ctx
        };
        let actions = super::resolve_click_behaviors(&el, &ctx, "click");
        assert_eq!(actions.len(), 1, "{widget}: one declared click behavior");
        super::run_click_behaviors(&actions, &ctx, st);
    }

    /// One click with modifiers, merged into the context as the web's mouse
    /// handler merges them (`merge_event_modifiers`).
    fn opacity_click_with(st: &mut AppState, widget: &str, shift: bool, alt: bool) {
        fn find<'a>(node: &'a serde_json::Value, id: &str) -> Option<&'a serde_json::Value> {
            match node {
                serde_json::Value::Object(m) if m.get("id").and_then(|v| v.as_str()) == Some(id) => Some(node),
                serde_json::Value::Object(m) => m.values().find_map(|v| find(v, id)),
                serde_json::Value::Array(a) => a.iter().find_map(|v| find(v, id)),
                _ => None,
            }
        }
        let mut ctx = crate::workspace::dock_panel::panel_body_eval_ctx_for(st, "opacity_panel_content")
            .expect("the Opacity body context");
        let ws = crate::interpreter::workspace::Workspace::load().expect("bundle");
        let el = find(ws.panel("opacity_panel_content").expect("opacity"), widget).expect(widget).clone();
        let actions = super::resolve_click_behaviors(&el, &ctx, "click");
        assert!(!actions.is_empty(), "{widget}: a declared click behavior");
        super::merge_event_modifiers(&mut ctx, alt, shift, false, false);
        super::run_click_behaviors(&actions, &ctx, st);
    }

    fn first_mask(st: &AppState) -> Option<(bool, bool, bool)> {
        let doc = st.tabs[st.active_tab].model.document();
        let path = doc.selection.first().expect("a selection").path.clone();
        doc.get_element(&path).expect("the element").common().mask.as_ref()
            .map(|m| (m.clip, m.invert, m.linked))
    }

    #[test]
    fn make_mask_on_the_web_runs_its_yaml_and_reads_the_clipping_preference() {
        for clipping in [true, false] {
            let mut st = opacity_web_state(clipping);
            assert_eq!(first_mask(&st), None, "the control: no mask before the click");
            opacity_click(&mut st, "op_make_mask");
            assert_eq!(first_mask(&st), Some((clipping, false, true)), "Make Mask, clipping={clipping}");
            opacity_click(&mut st, "op_link_indicator");
            assert_eq!(first_mask(&st), Some((clipping, false, false)), "the link indicator unlinks");
            opacity_click(&mut st, "op_clip");
            assert_eq!(first_mask(&st), Some((!clipping, false, false)), "Clip flips the shown value");
            opacity_click(&mut st, "op_invert_mask");
            assert_eq!(first_mask(&st), Some((!clipping, true, false)), "Invert Mask flips the shown value");
            opacity_click(&mut st, "op_make_mask");
            assert_eq!(first_mask(&st), None, "a second click releases");
        }
    }

    /// The previews on the web (row 169 slice 3): a plain click on the mask
    /// preview edits the mask, the content preview edits the content, and
    /// Shift on the mask preview toggles `mask.disabled`, each from its YAML
    /// through the web's click loop with the click's modifiers merged in.
    #[test]
    fn the_previews_on_the_web_run_their_yaml() {
        use crate::document::model::EditingTarget;
        let mut st = opacity_web_state(true);
        opacity_click(&mut st, "op_make_mask");
        let path = st.tabs[st.active_tab].model.document().selection[0].path.clone();
        let target = |st: &AppState| st.tabs[st.active_tab].model.editing_target.clone();
        opacity_click_with(&mut st, "op_mask_preview", false, false);
        assert_eq!(target(&st), EditingTarget::Mask(path.clone()), "a plain click edits the mask");
        opacity_click_with(&mut st, "op_preview", false, false);
        assert_eq!(target(&st), EditingTarget::Content, "the content preview edits the content");
        let disabled = |st: &AppState| { let doc = st.tabs[st.active_tab].model.document();
            doc.get_element(&path).and_then(|e| e.common().mask.as_ref().map(|m| m.disabled)) };
        opacity_click_with(&mut st, "op_mask_preview", true, false);
        assert_eq!(disabled(&st), Some(true), "Shift toggles mask.disabled");
        assert_eq!(target(&st), EditingTarget::Content, "and leaves the target");
        opacity_click_with(&mut st, "op_mask_preview", false, true);
        assert_eq!(st.tabs[st.active_tab].model.mask_isolation_path, Some(path.clone()), "Alt isolates");
    }

    /// Row 175: a panel slider that is not a Color field commits through the
    /// panel's own write, as the field beside it does. The Opacity slider
    /// writes the selection's opacity; until 2026-11-19 the web dropped any
    /// non-colour panel slider's value.
    #[test]
    fn a_non_colour_panel_slider_commits_through_the_panel_write() {
        let mut st = opacity_web_state(true);
        super::commit_panel_slider_value(&mut st, Some(PanelKind::Opacity), "opacity", 40.0);
        let doc = st.tabs[st.active_tab].model.document();
        let path = doc.selection[0].path.clone();
        let o = doc.get_element(&path).expect("the element").common().opacity;
        assert!((o - 0.4).abs() < 1e-9, "the element reads {o}");
    }

    /// The intercepts that bypassed the YAML are gone from the renderer. The
    /// needles are built at run time so this test's own text cannot match.
    #[test]
    fn the_web_renderer_has_no_native_opacity_mask_intercept() {
        let src = include_str!("renderer.rs");
        for widget in ["op_make_mask", "op_link_indicator"] {
            let needle = format!("id == {}{widget}{}", '"', '"');
            assert_eq!(src.matches(&needle).count(), 0, "a native intercept for {widget} remains");
        }
        // The two previews were keyed on their ids in render_placeholder.
        let needle = format!("(id == {q}op_preview{q} || id == {q}op_mask_preview{q})", q = '"');
        assert_eq!(src.matches(&needle).count(), 0, "a native intercept for the previews remains");
        // Clip and Invert Mask were keyed on their checkbox's bind.
        for bind in ["selection_mask_clip", "selection_mask_invert"] {
            let needle = format!("{}{bind}{} =>", '"', '"');
            assert_eq!(src.matches(&needle).count(), 0, "a native intercept for {bind} remains");
        }
    }

    // ── Save / Open Brush Library on the web route (STATUS-jas row 8) ──
    // The engine and Swift routes are pinned by the dialog-action corpus;
    // these drive the web runner, which hands library edits to the shared
    // runner by key and must carry its host queues back out.

    #[test]
    fn save_brush_library_runs_in_the_web_app_and_queues_one_write() {
        let mut st = AppState::new();
        st.brush_libraries = brush_lib(&["a", "b"]);
        let eff = serde_json::json!({"brush.save_library": {"library": "\"lib\"", "name": "\"My Set\""}});
        super::run_yaml_effects(std::slice::from_ref(&eff), &serde_json::json!({}), &mut st);
        assert_eq!(st.brush_libraries["my_set"]["name"], serde_json::json!("My Set"), "a new library");
        assert_eq!(st.brush_libraries["lib"]["name"], serde_json::json!("Lib"), "the source untouched");
        assert_eq!(brushes_panel_key(&st, "selected_library"), serde_json::json!("my_set"));
        assert_eq!(st.pending_writes.len(), 1, "one host write: {:?}", st.pending_writes);
        assert_eq!(st.pending_writes[0]["slug"], serde_json::json!("my_set"));
        assert_eq!(st.pending_writes[0]["manifest"]["name"], serde_json::json!("My Set"));
        // A second save QUEUES beside the first: the carry appends, it does not replace.
        let eff = serde_json::json!({"brush.save_library": {"library": "\"lib\"", "name": "\"Lib\""}});
        super::run_yaml_effects(std::slice::from_ref(&eff), &serde_json::json!({}), &mut st);
        assert_eq!(st.pending_writes.iter().map(|w| w["slug"].clone()).collect::<Vec<_>>(),
                   vec![serde_json::json!("my_set"), serde_json::json!("lib")]);
    }

    /// The web's own route for both Save menu rows: the deferred `open_dialog`
    /// carries the selected library and its NAME, which the action reads from
    /// `data.<kind>_libraries` (the engine and Swift routes are pinned by the
    /// dialog-action corpus).
    #[test]
    fn the_save_library_rows_open_their_dialog_with_the_library_name_on_the_web() {
        for (content, action, lib, name) in [
            ("swatches_panel_content", "save_swatch_library", "web_colors", "Web Colors"),
            ("brushes_panel_content", "save_brush_library", "default_brushes", "Default Brushes"),
            ("gradient_panel_content", "gradient_save_library", "neutrals", "Neutrals"),
        ] {
            let mut st = AppState::new();
            st.panel_state.entry("brushes_panel_content".into()).or_default()
                .insert("selected_library".into(), serde_json::json!("default_brushes"));
            let addr = crate::workspace::workspace::PanelAddr {
                group: crate::workspace::workspace::GroupAddr { dock_id: crate::workspace::workspace::DockId(0), group_idx: 0 },
                panel_idx: 0,
            };
            let deferred = crate::panels::panel_menu::dispatch_yaml_menu(content, action, addr, &mut st);
            let od = deferred.iter().find_map(|e| e.get("open_dialog")).unwrap_or_else(|| panic!("{action}: {deferred:?}"));
            assert_eq!(od["params"]["library"], serde_json::json!(lib), "{action}: {od}");
            assert_eq!(od["params"]["name"], serde_json::json!(name), "{action}: {od}");
        }
    }

    /// Row 147: the Gradient menu's transforms run in `panel_menu_ctx`'s panel,
    /// which must be the selection's gradient as the body draws it
    /// (`live_panel_state_table`), not the panel struct's black→white default.
    /// The struct is NOT synced first, as nothing syncs it on a selection.
    #[test]
    fn gradient_menu_transforms_read_the_selection_in_the_web_app() {
        use crate::geometry::element::{Color, Gradient, GradientStop, GradientType, GradientMethod, StrokeSubMode};
        use crate::interpreter::gradient_host::{self, GRADIENT_PANEL};
        use crate::panels::panel_menu::{dispatch_yaml_menu, is_enabled_from_yaml, panel_menu_ctx};
        let g = Gradient {
            gtype: GradientType::Linear, angle: 0.0, aspect_ratio: 100.0,
            method: GradientMethod::Classic, dither: false, stroke_sub_mode: StrokeSubMode::Within,
            stops: vec![
                GradientStop { color: Color::rgb(0.0, 1.0, 0.0), opacity: 100.0, location: 0.0, midpoint_to_next: 30.0 },
                GradientStop { color: Color::rgb(0.0, 0.0, 1.0), opacity: 100.0, location: 100.0, midpoint_to_next: 50.0 },
            ],
            nodes: Vec::new(),
            ..Gradient::default()
        };
        let addr = crate::workspace::workspace::PanelAddr {
            group: crate::workspace::workspace::GroupAddr { dock_id: crate::workspace::workspace::DockId(0), group_idx: 0 },
            panel_idx: 0,
        };
        let mut st = AppState::new();
        st.fill_on_top = true;
        select_first_rect(&mut st, Some(g));
        let ctx = panel_menu_ctx(GRADIENT_PANEL, &st);
        assert_eq!(ctx["panel"]["stops"][0]["color"], serde_json::json!("#00ff00"), "{}", ctx["panel"]);
        assert_eq!(ctx["panel"]["preview_state"], serde_json::json!(false));
        assert!(is_enabled_from_yaml(GRADIENT_PANEL, "gradient_reverse", &ctx));
        dispatch_yaml_menu(GRADIENT_PANEL, "gradient_reverse", addr, &mut st);
        let fill = |st: &AppState| gradient_host::live_values(st.tab().unwrap().model.document(), true)["stops"].clone();
        // green@0 (mid 30), blue@100 reversed: blue@0 (mid 70), green@100.
        let got = fill(&st);
        assert_eq!((&got[0]["color"], &got[0]["midpoint_to_next"], &got[1]["color"]),
                   (&serde_json::json!("#0000ff"), &serde_json::json!(70.0), &serde_json::json!("#00ff00")), "{got}");
        // A solid selection shows a seeded preview: the three rows are disabled.
        let mut solid = AppState::new();
        select_first_rect(&mut solid, None);
        let ctx = panel_menu_ctx(GRADIENT_PANEL, &solid);
        assert_eq!(ctx["panel"]["preview_state"], serde_json::json!(true), "{}", ctx["panel"]);
        for row in ["gradient_reverse", "gradient_distribute_stops", "gradient_reset_midpoints"] {
            assert!(!is_enabled_from_yaml(GRADIENT_PANEL, row, &ctx), "{row} on a solid selection");
        }
    }

    #[test]
    fn save_gradient_library_runs_in_the_web_app_and_the_new_library_becomes_active() {
        let mut st = AppState::new();
        let before = st.gradient_libraries["neutrals"].clone();
        let eff = serde_json::json!({"gradient.save_library": {"library": "\"neutrals\"", "name": "\"Warm Tones\""}});
        super::run_yaml_effects(std::slice::from_ref(&eff), &serde_json::json!({}), &mut st);
        assert_eq!(st.gradient_libraries["warm_tones"]["name"], serde_json::json!("Warm Tones"));
        assert_eq!(st.gradient_libraries["neutrals"], before, "the source untouched");
        assert_eq!(crate::panels::panel_menu::panel_menu_ctx("gradient_panel_content", &st)["panel"]["active_library_id"],
                   serde_json::json!("warm_tones"));
        let mut got = Vec::new();
        super::drain_pending_writes(&mut st, |f, _| got.push(f.to_string()));
        assert_eq!(got, vec!["warm_tones.json".to_string()], "a gradient library leaves as <id>.json");
    }

    #[test]
    fn save_swatch_library_runs_in_the_web_app_opens_selects_and_queues() {
        let mut st = AppState::new();
        let before = st.swatch_libraries["web_colors"].clone();
        let eff = serde_json::json!({"swatch.save_library": {"library": "\"web_colors\"", "name": "\"Sunset Palette\""}});
        super::run_yaml_effects(std::slice::from_ref(&eff), &serde_json::json!({}), &mut st);
        assert_eq!(st.swatch_libraries["sunset_palette"]["name"], serde_json::json!("Sunset Palette"));
        assert_eq!(st.swatch_libraries["web_colors"], before, "the source untouched");
        assert_eq!(st.swatches_panel.selected_library, "sunset_palette");
        assert_eq!(st.swatches_panel.open_libraries, serde_json::json!(
            [{"id": "web_colors", "collapsed": false}, {"id": "sunset_palette", "collapsed": false}]));
        assert_eq!(st.pending_writes.iter().map(|w| (w["kind"].clone(), w["slug"].clone())).collect::<Vec<_>>(),
                   vec![(serde_json::json!("swatch_library"), serde_json::json!("sunset_palette"))]);
        let mut got = Vec::new();
        super::drain_pending_writes(&mut st, |f, body| got.push((f.to_string(),
            serde_json::from_str::<serde_json::Value>(body).unwrap()["name"].clone())));
        assert_eq!(got, vec![("sunset_palette.json".to_string(), serde_json::json!("Sunset Palette"))],
                   "a swatch library leaves as <id>.json, the workspace/swatches/ shape");
    }

    #[test]
    fn drain_pending_writes_hands_each_write_to_the_sink_once_as_slug_json() {
        let mut st = AppState::new();
        st.pending_writes = vec![
            serde_json::json!({"kind": "brush_library", "slug": "my_set", "manifest": {"name": "My Set"}}),
            serde_json::json!({"kind": "brush_library", "slug": "lib", "manifest": {"name": "Lib"}}),
        ];
        let mut got: Vec<(String, serde_json::Value)> = Vec::new();
        super::drain_pending_writes(&mut st, |file, body| {
            got.push((file.to_string(), serde_json::from_str(body).expect("the body is JSON")));
        });
        assert_eq!(got, vec![
            ("my_set.json".to_string(), serde_json::json!({"name": "My Set"})),
            ("lib.json".to_string(), serde_json::json!({"name": "Lib"})),
        ]);
        assert!(st.pending_writes.is_empty(), "drained");
        super::drain_pending_writes(&mut st, |f, _| panic!("a drained queue wrote {f}"));
    }

    #[test]
    fn open_menu_runs_in_the_web_app_and_records_the_request() {
        let mut st = AppState::new();
        assert_eq!(st.pending_menu, None);
        let eff = serde_json::json!({"open_menu": {"id": "bp_menu_open_library"}});
        super::run_yaml_effects(std::slice::from_ref(&eff), &serde_json::json!({}), &mut st);
        assert_eq!(st.pending_menu.as_deref(), Some("bp_menu_open_library"));
    }

    #[test]
    fn the_brush_libraries_button_asks_for_the_open_library_submenu() {
        let mut st = AppState::new();
        super::dispatch_action_in("open_brush_libraries_menu", &serde_json::Map::new(), None, &mut st);
        assert_eq!(st.pending_menu.as_deref(), Some("bp_menu_open_library"));
    }

    /// The Gradient panel body's preset strip reads
    /// `data.gradient_libraries[panel.active_library_id].gradients`; the body
    /// context published only the brush and swatch libraries, so the strip
    /// read null on the web (the engine's twin was #969).
    #[test]
    fn the_gradient_panel_body_reads_the_bundles_gradient_libraries() {
        let st = AppState::new();
        let ctx = crate::workspace::dock_panel::panel_body_eval_ctx_for(&st, "gradient_panel_content")
            .expect("the body context");
        let strip = expr::eval("data.gradient_libraries[panel.active_library_id].gradients", &ctx);
        let n = super::super::effects::value_to_json(&strip).as_array().map(|a| a.len()).unwrap_or(0);
        assert!(n > 0, "the default library's gradients: {:?}", ctx["data"].as_object().map(|m| m.keys().collect::<Vec<_>>()));
    }

    /// A click on a tile of a gradient library, by what the shipped tile does: the
    /// selection takes the whole gradient, in one step, and the panel shows it, also
    /// where nothing is selected (GRADIENT.md, GRADIENT_TILE).
    #[test]
    fn a_gradient_tile_gives_the_whole_gradient_in_the_web_app() {
        fn tile(v: &serde_json::Value) -> Option<&serde_json::Value> {
            if v["type"] == "gradient_tile" { return Some(v); }
            v.as_object().map(|m| m.values().find_map(tile)).unwrap_or_else(|| v.as_array().and_then(|a| a.iter().find_map(tile)))
        }
        let ws = super::super::workspace::Workspace::load().unwrap();
        let effects = tile(ws.panel("gradient_panel_content").unwrap()).expect("the tile")["behavior"][0]["effects"].as_array().unwrap().clone();
        let g = serde_json::json!({"name": "Off to a side", "type": "radial", "angle": 30, "aspect_ratio": 50, "radius": 70, "center_x": 0.25, "spread_method": "reflect",
            "method": "classic", "dither": false, "stops": [{"color": "#ff0000", "opacity": 100, "location": 0},
                {"color": "#00ff00", "opacity": 40, "location": 30, "midpoint_to_next": 20}, {"color": "#0000ff", "opacity": 100, "location": 90}]});
        for selected in [true, false] {
            let mut st = AppState::new();
            select_first_rect(&mut st, None);
            if !selected {
                let mut doc = st.tabs[0].model.document().clone();
                doc.selection.clear();
                st.tabs[0].model.set_document_for_test(doc);
            }
            // The stop that is chosen is one that the new gradient has.
            st.gradient_panel.selected_stop_index = 6;
            super::run_yaml_effects(&effects, &serde_json::json!({"g": g}), &mut st);
            let held = |st: &AppState| st.tab().unwrap().model.document().get_element(&vec![0, 0]).unwrap().fill_gradient().cloned();
            if selected {
                let h = held(&st).expect("a gradient");
                assert_eq!((h.gtype, h.angle, h.aspect_ratio, h.radius, h.center_x, h.spread_method),
                           (crate::geometry::element::GradientType::Radial, 30.0, 50.0, 70.0, 0.25, crate::geometry::element::SpreadMethod::Reflect));
                assert_eq!(h.stops.iter().map(|s| (s.color.to_hex(), s.opacity, s.location, s.midpoint_to_next)).collect::<Vec<_>>(),
                           [("ff0000".to_string(), 100.0, 0.0, 50.0), ("00ff00".to_string(), 40.0, 30.0, 20.0), ("0000ff".to_string(), 100.0, 90.0, 50.0)]);
                st.tabs[0].model.undo();
            }
            assert!(held(&st).is_none(), "one step back, or nothing selected");
            assert_eq!((st.gradient_panel.gtype.as_str(), st.gradient_panel.angle, st.gradient_panel.stops.len()), ("radial", 30.0, 3), "the panel shows it");
            if !selected { assert_eq!(st.gradient_panel.selected_stop_index, 2); }
        }
        // One colour is no gradient, and two are.
        let read = |stops: usize| {
            let mut g = g.clone();
            g["stops"].as_array_mut().unwrap().truncate(stops);
            crate::interpreter::gradient_host::gradient_from_library(&g).map(|g| g.stops.len())
        };
        assert_eq!((read(1), read(2)), (None, Some(2)));
    }

    #[test]
    fn sort_brushes_by_name_runs_in_the_web_app() {
        let mut st = AppState::new();
        st.brush_libraries = brush_lib(&["b", "c", "a"]);
        let eff = serde_json::json!({"brush.sort_by_name": {"library": "\"lib\""}});
        super::run_yaml_effects(std::slice::from_ref(&eff), &serde_json::json!({}), &mut st);
        assert_eq!(brush_names(&st), vec!["a", "b", "c"]);
    }

    #[test]
    fn delete_brush_runs_in_the_web_app_and_clears_the_selection() {
        let mut st = AppState::new();
        st.brush_libraries = brush_lib(&["a", "b", "c"]);
        st.panel_state.entry("brushes_panel_content".into()).or_default()
            .insert("selected_brushes".into(), serde_json::json!(["a", "c"]));
        let eff = serde_json::json!({"brush.delete_selected": {"library": "\"lib\"", "slugs": "[\"a\", \"c\"]"}});
        super::run_yaml_effects(std::slice::from_ref(&eff), &serde_json::json!({}), &mut st);
        assert_eq!(brush_names(&st), vec!["b"]);
        assert_eq!(brushes_panel_key(&st, "selected_brushes"), serde_json::json!([]));
    }

    #[test]
    fn duplicate_brush_runs_in_the_web_app_and_selects_the_copies() {
        let mut st = AppState::new();
        st.brush_libraries = brush_lib(&["a", "b"]);
        let eff = serde_json::json!({"brush.duplicate_selected": {"library": "\"lib\"", "slugs": "[\"a\"]"}});
        super::run_yaml_effects(std::slice::from_ref(&eff), &serde_json::json!({}), &mut st);
        let names = brush_names(&st);
        assert_eq!(names.len(), 3, "{names:?}");
        assert_eq!(names[0], "a");
        assert_eq!(names[1], "a copy", "the copy follows its original");
        let selected = brushes_panel_key(&st, "selected_brushes");
        let copy_slug = st.brush_libraries["lib"]["brushes"][1]["slug"].clone();
        assert_eq!(selected, serde_json::json!([copy_slug]), "the copies become the selection");
    }

    // ── A panel's actions see that panel's scope (BRUSH_LIBRARY_UNDO.md) ──
    //
    // An action dispatched from a panel evaluated in `build_appstate_ctx`,
    // which carries no panel scope, so `panel.selected_library` was null for
    // every Brushes action. The panel's scope now fills the keys the app scope
    // lacks, and only those: a key the app scope defines is never overridden.

    #[test]
    fn a_brush_tile_click_selects_it_in_the_web_app() {
        let mut st = AppState::new();
        st.brush_libraries = brush_lib(&["a", "b"]);
        let eff = serde_json::json!({"select": {"target": "brush.slug", "list": "selected_brushes",
            "scope": "selected_library", "scope_value": "lib.id", "mode": "auto"}});
        let ctx = serde_json::json!({"brush": {"slug": "b"}, "lib": {"id": "lib"}, "event": {}});
        super::run_yaml_effects(std::slice::from_ref(&eff), &ctx, &mut st);
        assert_eq!(brushes_panel_key(&st, "selected_library"), serde_json::json!("lib"));
        assert_eq!(brushes_panel_key(&st, "selected_brushes"), serde_json::json!(["b"]));
    }

    #[test]
    fn an_action_dispatched_with_a_panel_scope_reads_it() {
        let mut st = AppState::new();
        st.brush_libraries = brush_lib(&["a", "b", "c"]);
        let scope = serde_json::json!({"selected_library": "lib", "selected_brushes": ["a", "c"]});
        super::dispatch_action_in("delete_brush", &serde_json::Map::new(), Some(&scope), &mut st);
        assert_eq!(brush_names(&st), vec!["b"]);
    }

    #[test]
    fn a_panel_scope_fills_only_the_keys_the_app_scope_lacks() {
        let mut ctx = serde_json::json!({"panel": {"selected_symbol": "star"}});
        super::merge_panel_scope(&mut ctx, &serde_json::json!({"selected_symbol": "moon", "selected_library": "lib"}));
        assert_eq!(ctx["panel"]["selected_symbol"], "star", "the app scope wins");
        assert_eq!(ctx["panel"]["selected_library"], "lib", "a missing key is filled");
        let mut none = serde_json::json!({});
        super::merge_panel_scope(&mut none, &serde_json::json!({"k": 1}));
        assert_eq!(none["panel"]["k"], 1, "a ctx with no panel gains one");
    }

    #[test]
    fn delete_brush_from_the_brushes_menu_deletes_the_selection() {
        let mut st = AppState::new();
        st.brush_libraries = brush_lib(&["a", "b", "c"]);
        let sel = st.panel_state.entry("brushes_panel_content".into()).or_default();
        sel.insert("selected_library".into(), serde_json::json!("lib"));
        sel.insert("selected_brushes".into(), serde_json::json!(["b"]));
        let addr = crate::workspace::workspace::PanelAddr {
            group: crate::workspace::workspace::GroupAddr { dock_id: crate::workspace::workspace::DockId(0), group_idx: 0 },
            panel_idx: 0,
        };
        crate::panels::brushes_panel::dispatch("delete_brush", addr, &mut st);
        assert_eq!(brush_names(&st), vec!["a", "c"]);
    }

    #[test]
    fn a_pick_of_an_undeclared_value_is_refused_and_changes_nothing() {
        let ws = crate::interpreter::workspace::Workspace::load().expect("bundle");
        let panel = ws.panel("layers_panel_content").expect("layers");
        let el = find_by_id(&panel["content"], "lp_filter_button").expect("lp_filter_button").clone();
        let mut st = AppState::new();
        st.layers_type_filter = ["path".to_string()].into_iter().collect();
        let ctx = serde_json::json!({"panel": {"type_filter": ["path"]}});
        assert!(!super::run_pick_behavior(&el, "no_such_type", false, &ctx, &mut st));
        assert_eq!(st.layers_type_filter.len(), 1);
    }

    // The tile also carries a `selected_in` bind for its highlight; the
    // shared `eval_selected_in` must report membership so the accent
    // outline shows once the brush is in `panel.selected_brushes`.
    #[test]
    fn eval_selected_in_matches_bundle_tile_shape() {
        // Mirror the tile: identity is read from the click behavior's
        // first `select.target` (here a literal), tested against the bound
        // list.
        let el = serde_json::json!({
            "type": "container",
            "bind": { "selected_in": "panel.selected_brushes" },
            "behavior": [{
                "event": "click",
                "effects": [{ "select": { "target": "\"acme/round\"", "list": "selected_brushes" } }]
            }]
        });
        let ctx_in = serde_json::json!({ "panel": { "selected_brushes": ["acme/round"] } });
        let ctx_out = serde_json::json!({ "panel": { "selected_brushes": ["acme/flat"] } });
        assert!(super::eval_selected_in(&el, &ctx_in), "tile is selected when its id is in the list");
        assert!(!super::eval_selected_in(&el, &ctx_out), "tile is not selected otherwise");
    }

    // ── CPTRIAGE: the Color panel's None controls were click-DEAD ─────
    //
    // `cp_none_btn` (set_fill_none) and `cp_none_swatch`
    // (set_active_color_none) both write `fill_color: null`, which DID clear
    // the default fill — and yet the behaviour_liveness sweep saw ZERO DOM
    // movement from either click. The write was fine; the READ-BACK was not.
    // The panel re-reads the fact through `build_live_state_map`, which
    // starts from the workspace defaults (`fill_color: "#ffffff"`) and only
    // OVERWROTE the key when a colour existed. With no colour there was
    // nothing to overwrite with, so the default showed through: the swatch
    // stayed white and every `state.fill_color == null` guard in color.yaml
    // (sliders / hex / colour bar disabled; Invert / Complement enabled)
    // read a colour. `build_appstate_ctx` — the ACTION-dispatch reader —
    // has always mapped `None -> Null`, so the two readers of one fact
    // disagreed inside the port; the reference interpreter and JasSwift both
    // keep the null in their store. These tests pin the panel-render reader
    // to the same answer, evaluating color.yaml's REAL bind expressions
    // against the REAL render ctx.
    fn build_color_render_ctx(st: &AppState) -> serde_json::Value {
        use crate::workspace::dock_panel::{
            build_live_panel_overrides, build_live_state_map, build_panel_state_subset,
        };
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace loads");
        let mut panel_map: serde_json::Map<String, serde_json::Value> =
            ws.panel_state_defaults("color_panel_content").into_iter().collect();
        let overrides = build_live_panel_overrides(st);
        for (k, v) in &overrides {
            if panel_map.contains_key(k) {
                panel_map.insert(k.clone(), v.clone());
            }
        }
        let state = build_panel_state_subset("color", &build_live_state_map(st));
        serde_json::json!({ "panel": panel_map, "state": state })
    }

    /// color.yaml, verbatim: the guard every slider / the hex field / the
    /// colour bar binds to `disabled`.
    const CP_DISABLED_GUARD: &str =
        "if state.fill_on_top then state.fill_color == null \
         else state.stroke_color == null";

    #[test]
    fn cptriage_none_click_is_visible_in_the_color_panel_ctx() {
        let mut st = make_state_with_colors("ffffff", "000000");
        let before = build_color_render_ctx(&st);
        assert!(!expr::eval(CP_DISABLED_GUARD, &before).to_bool(),
                "with a white fill the sliders start ENABLED");

        // Exactly what cp_none_btn dispatches (fill_on_top is true).
        dispatch_action("set_fill_none", &serde_json::Map::new(), &mut st);

        let after = build_color_render_ctx(&st);
        assert!(matches!(expr::eval("state.fill_color", &after), Value::Null),
                "the fill swatch's own bind must resolve to null, not to the \
                 workspace default — otherwise the swatch keeps painting white \
                 and the click looks dead");
        assert!(expr::eval(CP_DISABLED_GUARD, &after).to_bool(),
                "sliders / hex / colour bar must disable once the fill is None");
    }

    #[test]
    fn cptriage_stroke_none_click_is_visible_in_the_color_panel_ctx() {
        let mut st = make_state_with_colors("ffffff", "000000");
        st.fill_on_top = false;
        dispatch_action("set_stroke_none", &serde_json::Map::new(), &mut st);
        let after = build_color_render_ctx(&st);
        assert!(matches!(expr::eval("state.stroke_color", &after), Value::Null),
                "the stroke swatch's bind must resolve to null");
        assert!(expr::eval(CP_DISABLED_GUARD, &after).to_bool(),
                "with the stroke active and None, the controls disable too");
    }

    // The same fact reached from the OTHER direction: a selected element
    // with no fill. That case already published the empty-string "none"
    // encoding, so the swatch drew its indicator — but `== null` was still
    // false, so the sliders stayed enabled against the spec. One encoding
    // for one fact.
    #[test]
    fn cptriage_selected_element_without_fill_reports_none() {
        use crate::geometry::element::{CommonProps, Element, LayerElem, RectElem};
        use crate::document::document::{Document, ElementSelection};
        let mut st = make_state_with_colors("ffffff", "000000");
        if st.tabs.is_empty() {
            st.tabs.push(crate::workspace::app_state::TabState::new());
            st.active_tab = 0;
        }
        let rect = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: None,
            common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        });
        st.tabs[st.active_tab].model.set_document_for_test(Document {
            layers: vec![Element::Layer(LayerElem {
                children: vec![std::rc::Rc::new(rect)],
                isolated_blending: false,
                knockout_group: false,
                common: CommonProps::default(),
                color: None,
            })],
            selected_layer: 0,
            selection: vec![ElementSelection::all(vec![0, 0])],
            ..Document::default()
        });
        let ctx = build_color_render_ctx(&st);
        assert!(matches!(expr::eval("state.fill_color", &ctx), Value::Null),
                "a uniform no-fill selection reports None as null");
        assert!(expr::eval(CP_DISABLED_GUARD, &ctx).to_bool(),
                "sliders / hex / colour bar disable for a no-fill selection");
    }

    // ── COLORTIERS: each port was right about one thing ───────────────
    //
    // JYH ruled 2026-07-26 on the two architectural asymmetries the CPTRIAGE
    // sweep banked. Half 2 is Rust's to adopt: the ACTION-dispatch `state`
    // scope must be SELECTION-AWARE. Clicking Solid with a shape selected
    // asks "is THE SELECTION's fill none?", and `build_appstate_ctx` used to
    // answer from `st.app_default_fill` alone — so on a stroke-only shape the
    // guard read white, the click was a silent no-op, and JasSwift (already
    // selection-aware) painted it. Cross-language pin:
    // test_fixtures/actions/fill_stroke_action_scope.json.

    /// A one-rect document with the given paint, selected, installed in `st`.
    fn select_one_rect(st: &mut AppState, fill: Option<Fill>, stroke: Option<Stroke>) {
        use crate::geometry::element::{CommonProps, Element, LayerElem, RectElem};
        use crate::document::document::{Document, ElementSelection};
        if st.tabs.is_empty() {
            st.tabs.push(crate::workspace::app_state::TabState::new());
            st.active_tab = 0;
        }
        let rect = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill, stroke,
            common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        });
        st.tabs[st.active_tab].model.set_document_for_test(Document {
            layers: vec![Element::Layer(LayerElem {
                children: vec![std::rc::Rc::new(rect)],
                isolated_blending: false,
                knockout_group: false,
                common: CommonProps::default(),
                color: None,
            })],
            selected_layer: 0,
            selection: vec![ElementSelection::all(vec![0, 0])],
            ..Document::default()
        });
    }

    fn r470_num(v: Option<&serde_json::Value>) -> Option<f64> {
        v.and_then(|x| x.as_f64())
    }

    fn r470_state_with_a_tab() -> AppState {
        let mut st = make_state_with_colors("ffffff", "000000");
        st.tabs.push(crate::workspace::app_state::TabState::new());
        st.active_tab = 0;
        st
    }

    #[test]
    fn a_tool_options_ok_keeps_its_keys_for_its_document() {
        use crate::workspace::dock_panel::{build_live_state_map, build_tool_state_map};
        let mut st = r470_state_with_a_tab();
        // Positive control: declared default before any OK.
        assert_eq!(
            r470_num(build_live_state_map(&st).get("paintbrush_fidelity")),
            Some(3.0),
            "default paintbrush_fidelity",
        );

        let params: serde_json::Map<String, serde_json::Value> = serde_json::from_value(
            serde_json::json!({
                "fidelity": 5,
                "fill_new_strokes": true,
                "keep_selected": true,
                "edit_selected_paths": false,
                "edit_within": 20,
            }),
        ).unwrap();
        dispatch_action("paintbrush_tool_options_confirm", &params, &mut st);

        let live = build_live_state_map(&st);
        assert_eq!(r470_num(live.get("paintbrush_fidelity")), Some(5.0), "the live state map");
        assert_eq!(live.get("paintbrush_keep_selected"), Some(&serde_json::json!(true)));
        let bridged = build_tool_state_map(&st);
        assert_eq!(r470_num(bridged.get("paintbrush_fidelity")), Some(5.0), "the tool bridge");
        let ctx = build_appstate_ctx(&serde_json::Map::new(), &st);
        assert_eq!(
            r470_num(ctx.get("state").and_then(|s| s.get("paintbrush_fidelity"))),
            Some(5.0),
            "the action scope",
        );

        // Per document: a second tab reads the default in both maps.
        st.tabs.push(crate::workspace::app_state::TabState::new());
        st.active_tab = 1;
        assert_eq!(
            r470_num(build_live_state_map(&st).get("paintbrush_fidelity")),
            Some(3.0),
            "second tab live state map",
        );
        assert_eq!(
            r470_num(build_tool_state_map(&st).get("paintbrush_fidelity")),
            Some(3.0),
            "second tab tool bridge",
        );

        // Switching back to the first tab restores its 5.
        st.active_tab = 0;
        assert_eq!(
            r470_num(build_live_state_map(&st).get("paintbrush_fidelity")),
            Some(5.0),
            "first tab live state map restored",
        );
        assert_eq!(
            r470_num(build_tool_state_map(&st).get("paintbrush_fidelity")),
            Some(5.0),
            "first tab tool bridge restored",
        );
    }

    #[test]
    fn an_ok_in_the_second_tab_is_that_documents() {
        use crate::workspace::dock_panel::build_live_state_map;
        let mut st = r470_state_with_a_tab();
        st.tabs.push(crate::workspace::app_state::TabState::new());
        st.active_tab = 1;

        let params: serde_json::Map<String, serde_json::Value> = serde_json::from_value(
            serde_json::json!({
                "fidelity": 7,
                "fill_new_strokes": false,
                "keep_selected": true,
                "edit_selected_paths": true,
                "edit_within": 12,
            }),
        ).unwrap();
        dispatch_action("paintbrush_tool_options_confirm", &params, &mut st);

        assert_eq!(
            r470_num(build_live_state_map(&st).get("paintbrush_fidelity")),
            Some(7.0),
            "second tab holds its own write",
        );
        st.active_tab = 0;
        assert_eq!(
            r470_num(build_live_state_map(&st).get("paintbrush_fidelity")),
            Some(3.0),
            "first tab stays at default",
        );
    }

    #[test]
    fn a_declared_key_is_coerced_by_its_declared_type() {
        use crate::workspace::dock_panel::build_live_state_map;
        let mut st = r470_state_with_a_tab();

        // Enum: valid value accepted, invalid value refused.
        let mut m = serde_json::Map::new();
        m.insert("shear_axis".into(), serde_json::json!("vertical"));
        apply_set_effects(&m, &mut st);
        assert_eq!(
            build_live_state_map(&st).get("shear_axis"),
            Some(&serde_json::json!("vertical")),
        );

        let mut m = serde_json::Map::new();
        m.insert("shear_axis".into(), serde_json::json!("diagonal"));
        apply_set_effects(&m, &mut st);
        assert_eq!(
            build_live_state_map(&st).get("shear_axis"),
            Some(&serde_json::json!("vertical")),
        );

        // Number: non-numeric string refused, default stands.
        let mut m = serde_json::Map::new();
        m.insert("paintbrush_fidelity".into(), serde_json::json!("abc"));
        apply_set_effects(&m, &mut st);
        assert_eq!(
            r470_num(build_live_state_map(&st).get("paintbrush_fidelity")),
            Some(3.0),
        );

        // Nullable string: takes a string and then null.
        let mut m = serde_json::Map::new();
        m.insert("stroke_brush".into(), serde_json::json!("a_brush"));
        apply_set_effects(&m, &mut st);
        assert_eq!(
            build_live_state_map(&st).get("stroke_brush"),
            Some(&serde_json::json!("a_brush")),
        );

        let mut m = serde_json::Map::new();
        m.insert("stroke_brush".into(), serde_json::Value::Null);
        apply_set_effects(&m, &mut st);
        assert_eq!(
            build_live_state_map(&st).get("stroke_brush"),
            Some(&serde_json::Value::Null),
        );
    }

    #[test]
    fn each_tool_options_family_keeps_its_keys() {
        use crate::workspace::dock_panel::{build_live_state_map, build_tool_state_map};
        let mut st = r470_state_with_a_tab();

        // Scale Options OK
        let scale_params: serde_json::Map<String, serde_json::Value> = serde_json::from_value(
            serde_json::json!({
                "uniform": true,
                "uniform_pct": 150,
                "horizontal_pct": 100,
                "vertical_pct": 100,
                "scale_strokes": true,
                "scale_corners": true,
                "preview": false,
                "copy": false,
            }),
        ).unwrap();
        dispatch_action("scale_options_confirm", &scale_params, &mut st);
        assert_eq!(
            r470_num(build_live_state_map(&st).get("scale_uniform_pct")),
            Some(150.0),
            "Scale OK keeps scale_uniform_pct",
        );

        // Eyedropper Tool Options OK
        let eyedropper_params: serde_json::Map<String, serde_json::Value> = serde_json::from_value(
            serde_json::json!({
                "fill": false,
                "stroke": true,
                "stroke_color": true,
                "stroke_weight": true,
                "stroke_cap_join": true,
                "stroke_align": true,
                "stroke_dash": true,
                "stroke_arrowheads": true,
                "stroke_profile": true,
                "stroke_brush": true,
                "opacity": true,
                "opacity_alpha": true,
                "opacity_blend": true,
                "character": true,
                "character_font": true,
                "character_size": true,
                "character_leading": true,
                "character_kerning": true,
                "character_tracking": true,
                "character_color": true,
                "paragraph": true,
                "paragraph_align": true,
                "paragraph_indent": true,
                "paragraph_space": true,
                "paragraph_hyphenate": true,
            }),
        ).unwrap();
        dispatch_action("eyedropper_tool_options_confirm", &eyedropper_params, &mut st);
        assert_eq!(
            build_live_state_map(&st).get("eyedropper_fill"),
            Some(&serde_json::json!(false)),
            "Eyedropper OK keeps eyedropper_fill",
        );

        // Blob Brush Tool Options OK
        let blob_params: serde_json::Map<String, serde_json::Value> = serde_json::from_value(
            serde_json::json!({
                "fidelity": 5,
                "keep_selected": false,
                "merge_only_with_selection": false,
                "size": 10,
                "angle": 0,
                "roundness": 100,
            }),
        ).unwrap();
        dispatch_action("blob_brush_tool_options_confirm", &blob_params, &mut st);
        assert_eq!(
            r470_num(build_live_state_map(&st).get("blob_brush_fidelity")),
            Some(5.0),
            "Blob Brush OK keeps blob_brush_fidelity in live state map",
        );
        assert_eq!(
            r470_num(build_tool_state_map(&st).get("blob_brush_fidelity")),
            Some(5.0),
            "Blob Brush OK keeps blob_brush_fidelity in tool bridge",
        );
    }

    #[test]
    fn the_action_scopes_read_the_shown_tabs_align_key() {
        let mut st = make_state_with_colors("ffffff", "000000");
        while st.tabs.len() < 2 {
            st.tabs.push(crate::workspace::app_state::TabState::new());
        }
        st.active_tab = 0;
        st.set_align_key(Some(vec![0, 2]));
        let ctx = build_appstate_ctx(&serde_json::Map::new(), &st);
        assert!(matches!(
            expr::eval("\"\" + as_path(state.align_key_object_path)", &ctx),
            Value::Str(ref s) if s == "0.2"
        ));
        for expr_str in ["panel.key_object_path", "state.align_key_object_path"] {
            let sps = serde_json::json!({"key": "key_object_path", "value": expr_str});
            apply_set_panel_state_with_ctx(sps.as_object().unwrap(), &mut st, None);
            assert_eq!(st.align_key(), Some(vec![0, 2]), "expr {expr_str}");
        }
        st.active_tab = 1;
        let ctx_b = build_appstate_ctx(&serde_json::Map::new(), &st);
        assert!(matches!(expr::eval("state.align_key_object_path", &ctx_b), Value::Null));
    }

    #[test]
    fn the_action_scope_carries_the_layers_collapse_and_rename() {
        use crate::workspace::app_state::TabState;
        // An action's `tree_visible_rows(..)` reads these two keys; without them
        // a Shift-click range ran over a collapsed group's hidden children.
        let mut st = make_state_with_colors("ffffff", "000000");
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        let empty = build_appstate_ctx(&serde_json::Map::new(), &st);
        assert!(matches!(expr::eval("panel.collapsed_paths.length", &empty), Value::Number(n) if n == 0.0));
        assert!(matches!(expr::eval("panel.renaming_element", &empty), Value::Null));
        st.panel_view_mut().unwrap().layers_collapsed.insert(vec![1]);
        st.panel_view_mut().unwrap().layers_collapsed.insert(vec![0, 2]);
        st.panel_view_mut().unwrap().layers_renaming = Some(vec![0, 1]);
        let ctx = build_appstate_ctx(&serde_json::Map::new(), &st);
        assert!(matches!(expr::eval("panel.collapsed_paths.length", &ctx), Value::Number(n) if n == 2.0));
        assert!(matches!(expr::eval("\"\" + as_path(panel.collapsed_paths[0])", &ctx), Value::Str(ref s) if s == "0.2"),
                "sorted, as markers");
        assert!(matches!(expr::eval("\"\" + as_path(panel.renaming_element)", &ctx), Value::Str(ref s) if s == "0.1"));
    }

    /// Row 78: the reveal runs when the selection CHANGES. A user's collapse
    /// of a container holding an unchanged selection sticks (it reopened on
    /// every render before), and a selected container itself stays collapsed.
    /// Twin of Swift's LayersRevealTests.
    #[test]
    fn the_layers_reveal_runs_on_a_selection_change_only() {
        use crate::workspace::app_state::TabState;
        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        st.panel_view_mut().unwrap().layers_collapsed.insert(vec![0]);
        st.panel_view_mut().unwrap().layers_collapsed.insert(vec![1]);
        st.panel_view_mut().unwrap().layers_collapsed.insert(vec![0, 1]);
        let sel = vec![vec![0, 1]];
        reveal_layers_selection_if_changed(&mut st, &sel);
        assert_eq!(st.layers_collapsed_paths(), vec![vec![0, 1], vec![1]], "[0] opens; the selected [0,1] and the unrelated [1] stay");
        // The user collapses [0] again; the same selection does not reopen it.
        st.panel_view_mut().unwrap().layers_collapsed.insert(vec![0]);
        reveal_layers_selection_if_changed(&mut st, &sel);
        assert!(st.layers_collapsed_paths().contains(&vec![0]), "an unchanged selection does not reveal");
        // A changed selection does.
        reveal_layers_selection_if_changed(&mut st, &[vec![0, 0, 3]]);
        assert!(!st.layers_collapsed_paths().contains(&vec![0]), "a new selection under [0] opens it");
        assert!(st.layers_collapsed_paths().contains(&vec![1]));
    }

    /// Row 74, on the declared breadcrumb (row 210 removed the web's own bar,
    /// whose `tree_breadcrumb` this used to pin): a segment is labelled as its
    /// tree row, by `lp_breadcrumb_segment`'s own expression (read from
    /// layers.yaml's bytes, never retyped), in the Layers body's real render
    /// scope. A named layer shows its name, a named group its name, an
    /// unnamed one `<Group>`, and a path with no element has no segment.
    #[test]
    fn the_isolation_breadcrumb_names_a_named_group() {
        use crate::document::document::Document;
        use crate::geometry::element::{CommonProps, Element, GroupElem, LayerElem};
        use std::rc::Rc;
        let named = |n: &str| CommonProps { name: Some(n.into()), ..Default::default() };
        let group = |c: CommonProps| Element::Group(GroupElem {
            children: Vec::new(), isolated_blending: false, knockout_group: false, common: c,
        });
        let layer = Element::Layer(LayerElem {
            children: vec![Rc::new(group(named("Wheels"))), Rc::new(group(CommonProps::default()))],
            isolated_blending: false, knockout_group: false, common: named("Car"),
            color: None,
        });
        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(crate::workspace::app_state::TabState::new());
            st.active_tab = 0;
        }
        st.tabs[st.active_tab].model.set_document_for_test(Document { layers: vec![layer], ..Document::default() });
        for p in [vec![0], vec![0, 0], vec![0, 1], vec![0, 9]] {
            st.isolation_stack_mut().expect("a tab").push(p);
        }
        let ctx = crate::workspace::dock_panel::panel_body_eval_ctx_for(&st, "layers_panel_content")
            .expect("the workspace loads");
        let yaml = std::fs::read_to_string("../workspace/panels/layers.yaml").expect("layers.yaml");
        let seg = &yaml[yaml.find("id: lp_breadcrumb_segment").expect("the declared segment")..];
        let open = seg.find("content: \"{{").expect("the segment's content") + "content: \"{{".len();
        let expr = &seg[open..open + seg[open..].find("}}").expect("its close")];
        let rows = ctx["active_document"]["element_tree"].as_array().expect("element_tree").clone();
        let mut got = Vec::new();
        for path in [&[0u64][..], &[0, 0], &[0, 1], &[0, 9]] {
            let want = serde_json::json!(path);
            let row = rows.iter().find(|r| {
                r.get("path").map(|v| v.get("__path__").unwrap_or(v).clone()) == Some(want.clone())
            });
            if let Some(r) = row {
                let mut c = ctx.clone();
                c["level"] = r.clone();
                got.push(format!("{:?}", crate::interpreter::expr::eval(expr, &c)));
            }
        }
        assert!(crate::interpreter::menu_state::eval_bool(
            "tree_rows_at(active_document.element_tree, panel.isolation_stack).length == 3", &ctx),
            "three of the four paths have a row; the fourth draws no segment");
        assert_eq!(got.len(), 3, "rows: {got:?}");
        assert!(got[0].contains("Car") && got[1].contains("Wheels") && got[2].contains("<Group>"),
                "segment labels {got:?} from expression {expr:?}");
    }

    #[test]
    fn colortiers_action_scope_reads_the_selection_not_the_app_default() {
        // App default fill: white. Selection: a stroke-only rect. The two
        // disagree, and the action must believe the selection.
        let mut st = make_state_with_colors("ffffff", "000000");
        select_one_rect(&mut st, None, Some(Stroke::new(Color::BLACK, 1.0)));
        let ctx = build_appstate_ctx(&serde_json::Map::new(), &st);
        assert!(matches!(expr::eval("state.fill_color", &ctx), Value::Null),
                "the ACTION scope must report the SELECTION's None, not the \
                 app default's white — set_fill_type_solid's guard is exactly \
                 this comparison");

        // And the click therefore lands: Solid restores black on the selection.
        dispatch_action("set_fill_type_solid", &serde_json::Map::new(), &mut st);
        let doc = st.tabs[st.active_tab].model.document();
        let fill = crate::document::controller::selection_fill_summary(doc);
        assert!(matches!(fill,
                    crate::document::controller::FillSummary::Uniform(Some(f))
                        if f.color.to_hex() == "000000"),
                "clicking Solid on a stroke-only selection paints it black");
    }

    #[test]
    fn colortiers_action_scope_leaves_the_default_standing_for_mixed() {
        // Mixed is the THIRD outcome and it is not None: the reader publishes
        // nothing, so the declared workspace default stands and Solid is a
        // no-op (a colour edit would apply to the whole selection).
        use crate::geometry::element::{CommonProps, Element, LayerElem, RectElem};
        use crate::document::document::{Document, ElementSelection};
        let mut st = make_state_with_colors("ffffff", "000000");
        st.tabs.push(crate::workspace::app_state::TabState::new());
        st.active_tab = st.tabs.len() - 1;
        let rect = |fill: Option<Fill>| Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill, stroke: None,
            common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        });
        st.tabs[st.active_tab].model.set_document_for_test(Document {
            layers: vec![Element::Layer(LayerElem {
                children: vec![
                    std::rc::Rc::new(rect(Some(Fill::new(Color::from_hex("ff0000").unwrap())))),
                    std::rc::Rc::new(rect(None)),
                ],
                isolated_blending: false,
                knockout_group: false,
                common: CommonProps::default(),
                color: None,
            })],
            selected_layer: 0,
            selection: vec![ElementSelection::all(vec![0, 0]),
                            ElementSelection::all(vec![0, 1])],
            ..Document::default()
        });
        let ctx = build_appstate_ctx(&serde_json::Map::new(), &st);
        assert_eq!(expr::eval("state.fill_color", &ctx).to_string_coerce(), "#ffffff",
                   "Mixed publishes nothing, so the workspace default stands — \
                    absent is not null");
    }

    // Half 1 is SWIFT's to adopt, and this is the shape it adopts: the app
    // tier lives ABOVE the tabs, so File > New carries the user's colour
    // forward. Set a red with nothing selected, hit New, and you are mid-flow
    // — nobody thinks of "current fill" as a property of the file. Mirrored by
    // JasSwift's `appDefaultsSurviveFileNew` (JasSwift/Tests/Interpreter/
    // LiveStateMapTests.swift), which is the arm this pin exists to hold
    // honest.
    #[test]
    fn colortiers_app_default_survives_a_new_document() {
        use crate::workspace::app_state::TabState;
        use crate::workspace::dock_panel::build_live_state_map;
        let mut st = make_state_with_colors("ffffff", "000000");
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        // Nothing selected: the colour lands on the defaults, not a shape.
        let mut params = serde_json::Map::new();
        params.insert("color".into(), serde_json::json!("#ff0000"));
        dispatch_action("set_active_color", &params, &mut st);
        assert_eq!(build_live_state_map(&st)["fill_color"], serde_json::json!("#ff0000"));

        // File > New (menu_bar.rs's "new" arm, verbatim).
        st.add_tab(TabState::new());
        assert_eq!(st.tabs.len(), 2, "the new document is its own tab");
        assert!(st.tab().unwrap().model.default_fill.is_none(),
                "the fresh tab's own tier starts empty — the answer below can \
                 only come from the tier ABOVE the tabs");
        assert_eq!(build_live_state_map(&st)["fill_color"], serde_json::json!("#ff0000"),
                   "the fill/stroke defaults are WORKSPACE state: a new document \
                    inherits the colour the user is mid-flow with");
    }

    // The Color panel's SLIDERS are a second reader of the same tiers, and
    // `build_live_panel_overrides` resolves them itself (it needs the channel
    // decomposition, not the hex). So it gets the same pin: after File > New
    // the answer can only come from the tier above the tabs. This is the arm
    // that holds JasSwift's `colorPanelSlidersReadTheAppTierAfterFileNew`
    // honest — that reader had NO app tier and fell back to color.yaml's
    // stored 255/255/255 while its own fill swatch painted red (COLORTIERS
    // repair).
    #[test]
    fn colortiers_panel_sliders_read_the_app_tier_after_a_new_document() {
        use crate::workspace::app_state::TabState;
        use crate::workspace::dock_panel::build_live_panel_overrides;
        let mut st = make_state_with_colors("ffffff", "000000");
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        let mut params = serde_json::Map::new();
        params.insert("color".into(), serde_json::json!("#ff0000"));
        dispatch_action("set_active_color", &params, &mut st);
        st.add_tab(TabState::new());
        assert!(st.tab().unwrap().model.default_fill.is_none(),
                "the fresh tab's own tier is empty — only the tier above answers");
        let overrides = build_live_panel_overrides(&st);
        assert_eq!(overrides["hex"], serde_json::json!("ff0000"),
                   "the sliders read the app tier, exactly as the swatch does");
        assert_eq!(overrides["r"], serde_json::json!(255));
        assert_eq!(overrides["g"], serde_json::json!(0));
        assert_eq!(overrides["bl"], serde_json::json!(0));
    }

    // The WRITE half of the same reader. A slider's `oninput` / `onchange` and
    // a value box's `onchange` all hand `compute_color_from_panel` the map
    // `ctx.get("panel")` holds — the panel defaults ALREADY overlaid by
    // `build_live_panel_overrides` — so the dragged channel mixes with the
    // channels of the active PAINT, not with `color.yaml`'s stored ones.
    //
    // This arm was already correct; the pin exists to hold JasSwift's
    // `colorPanelChannelDragReadsTheAppTierAfterFileNew` honest. That port's
    // write path was a SECOND reader with no app tier, so after File > New its
    // panel displayed the app tier's red while a Brightness drag on the same
    // panel computed from the store's white and committed mid GREY (808080)
    // where this one commits dark red (800000) — COLORTIERS repair 2.
    #[test]
    fn colortiers_channel_drag_reads_the_app_tier_after_a_new_document() {
        use crate::workspace::app_state::TabState;
        let mut st = make_state_with_colors("ffffff", "000000");
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        let mut params = serde_json::Map::new();
        params.insert("color".into(), serde_json::json!("#ff0000"));
        dispatch_action("set_active_color", &params, &mut st);
        st.add_tab(TabState::new());

        let ctx = build_color_render_ctx(&st);
        let panel = ctx.get("panel").expect("the render ctx carries the panel map");
        // color.yaml's stored HSB channels are WHITE (h=0 s=0 b=100): a write
        // path reading them alone mixes the drag with white.
        assert_eq!(panel["s"], serde_json::json!(100),
                   "the overlay has already replaced the stored s=0 with the \
                    app tier's red");
        let color = compute_color_from_panel("b", 50.0, panel)
            .expect("hsb is a known mode");
        assert_eq!(color.to_hex(), "800000",
                   "Brightness 50 on RED is dark red; on color.yaml's stored \
                    white it would be mid grey");
    }

    // `active_color()` (read by the native `color_panel_view`, and historically
    // by the native Invert / Complement menu before those moved to YAML) used
    // to reach the app tier only when there was NO tab — so after File > New
    // (fresh tab, empty per-document tier, colour held above the tabs) it
    // answered None while the panel beside it displayed the colour. Symmetric
    // with JasSwift before COLORTIERS repair 2; fixed in both ports together.
    #[test]
    fn colortiers_invert_stays_available_after_a_new_document() {
        use crate::workspace::app_state::TabState;
        let mut st = make_state_with_colors("ffffff", "000000");
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        let mut params = serde_json::Map::new();
        params.insert("color".into(), serde_json::json!("#ff0000"));
        dispatch_action("set_active_color", &params, &mut st);
        st.add_tab(TabState::new());
        assert!(st.tab().unwrap().model.default_fill.is_none(),
                "the fresh tab's own tier is empty");
        assert_eq!(st.active_color().map(|c| c.to_hex()),
                   Some("ff0000".to_string()),
                   "falls back to the app tier, matching the default tiers the \
                    panel displays");
    }

    // The independent witness for the shared `element_tree` fixture: the web
    // tree's own walker (older than the fixture) agrees on every row's path,
    // order, depth, display name, container-ness and selection.
    #[test]
    fn the_web_tree_walker_agrees_with_the_element_tree_fixture() {
        let raw = include_str!(concat!("../../../test_fixtures/", "layers/element_tree.json"));
        let fx: serde_json::Value = serde_json::from_str(raw).unwrap();
        let mut compared = 0;
        for case in fx["cases"].as_array().unwrap() {
            let doc = crate::geometry::test_json::test_json_to_document(&case["document"].to_string());
            let rows = tree_flatten_layers(&doc.layers, &doc.selected_paths().into_iter().collect(),
                                           &TreeHashSet::default(), &[], &None);
            let want = case["expected"].as_array().unwrap();
            assert_eq!(rows.len(), want.len(), "{}", case["name"]);
            for (r, w) in rows.iter().zip(want) {
                let path: Vec<usize> = serde_json::from_value(w["path"].clone()).unwrap();
                assert_eq!(r.path, path, "{}", case["name"]);
                assert_eq!(r.depth as u64, w["depth"].as_u64().unwrap());
                let name = w["name"].as_str().unwrap();
                let shown = if name.is_empty() { format!("<{}>", w["type_label"].as_str().unwrap()) } else { name.to_string() };
                assert_eq!(r.display_name, shown);
                assert_eq!(r.is_container, w["is_container"].as_bool().unwrap());
                assert_eq!(r.is_selected, w["element_selected"].as_bool().unwrap(), "{:?}", r.path);
                compared += 1;
            }
        }
        assert!(compared >= 5, "rows compared: {compared}");
    }

    // The Layers-row rename commits on EVERY target (it used to exit without
    // committing on non-wasm builds, which could not read the DOM): the input's
    // draft, or the initial name when nothing was typed; empty clears the name.
    #[test]
    fn a_layer_rename_commits_its_draft_as_one_undo_step() {
        use crate::workspace::app_state::TabState;
        let mut st = make_state_with_colors("ffffff", "000000");
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        let name = |st: &AppState| st.tab().unwrap().model.document().layers[0].common().name.clone();
        let before = name(&st);
        // Not the row being renamed: nothing.
        st.panel_view_mut().unwrap().layers_rename_draft = Some("Other".into());
        commit_layer_rename(&mut st, &[0], "Initial");
        assert_eq!(name(&st), before, "no rename in progress: nothing commits");
        st.panel_view_mut().unwrap().layers_renaming = Some(vec![0]);
        st.panel_view_mut().unwrap().layers_rename_draft = Some("Renamed".into());
        commit_layer_rename(&mut st, &[0], "Initial");
        assert_eq!(name(&st).as_deref(), Some("Renamed"));
        assert!(
            st.layers_renaming().is_none() && st.panel_view_mut().unwrap().layers_rename_draft.is_none(),
            "rename mode ends"
        );
        st.tab_mut().unwrap().model.undo();
        assert_eq!(name(&st), before, "one undo step");
        st.panel_view_mut().unwrap().layers_renaming = Some(vec![0]);
        commit_layer_rename(&mut st, &[0], "Initial");
        assert_eq!(name(&st).as_deref(), Some("Initial"), "nothing typed: the initial name");
        st.panel_view_mut().unwrap().layers_renaming = Some(vec![0]);
        st.panel_view_mut().unwrap().layers_rename_draft = Some(String::new());
        commit_layer_rename(&mut st, &[0], "Initial");
        assert_eq!(name(&st), None, "empty clears the name");
    }

    // STATUS-jas item 36: Edit > Undo / Redo run their actions' YAML
    // (`doc.op: {op: undo|redo}`), as the menu, the keyboard and the engine's
    // key door now do, rather than a native `model.undo()` per route.
    #[test]
    fn undo_and_redo_run_their_yaml() {
        use crate::workspace::app_state::TabState;
        let mut st = make_state_with_colors("ffffff", "000000");
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        let before = st.tab().unwrap().model.document().layers.len();
        {
            let m = &mut st.tab_mut().unwrap().model;
            let mut doc = m.document().clone();
            doc.layers.push(doc.layers[0].clone());
            m.edit_document(doc);
        }
        assert_eq!(st.tab().unwrap().model.document().layers.len(), before + 1,
                   "the control: the edit landed");
        dispatch_action("undo", &serde_json::Map::new(), &mut st);
        assert_eq!(st.tab().unwrap().model.document().layers.len(), before, "undo ran");
        dispatch_action("redo", &serde_json::Map::new(), &mut st);
        assert_eq!(st.tab().unwrap().model.document().layers.len(), before + 1, "redo ran");
    }

    // …and the tier is a seed, not a floor: the YAML None route clears BOTH
    // tiers, so `active_color()` still answers None there (as does
    // `build_live_state_map`, which color.yaml's `enabled_when` reads to keep
    // Invert / Complement disabled; COLOR.md, None state).
    #[test]
    fn colortiers_invert_is_still_disabled_for_an_explicit_none() {
        use crate::workspace::app_state::TabState;
        let mut st = make_state_with_colors("ffffff", "000000");
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        dispatch_action("set_fill_none", &serde_json::Map::new(), &mut st);
        assert!(st.app_default_fill.is_none(), "the None route clears both tiers");
        assert!(st.active_color().is_none(),
                "no default tier resolves after explicit None");
    }

    // A null colour has TWO meanings and the value alone cannot tell them
    // apart: `state.fill_color` null means "the user set this attribute to
    // None" (draw the red-diagonal indicator), while
    // `active_document.recent_colors.3` null means "that slot is empty" (draw a
    // hollow placeholder). The decision is read off the bind's declaration.
    // ── COLORTIERS: the RENDER half gets vectors of its own ───────────
    //
    // Only the PREDICATE (`null_color_means_none`) had a test. The white face,
    // the red diagonal and the empty-string arm had none, in either port —
    // `color_panel_content` is Path-B-excluded so no widget_tree golden sees
    // this widget, and the harness has no none-indicator check. Reverting the
    // whole `explicit_none` plumbing left every unit test, every golden and
    // every gui_drive check GREEN. These are the vectors that red instead.
    //
    // Mirrored in JasSwift by ColorSwatchFaceTests.swift, function for function.

    /// A `color_swatch` element with the given `bind.color`, as color.yaml
    /// declares it.
    fn swatch_el(bind_color: &str) -> serde_json::Value {
        serde_json::json!({ "type": "color_swatch", "bind": { "color": bind_color } })
    }

    /// The Color panel's own render scope, reduced to what a swatch reads: the
    /// fill is NONE, the stroke is black, and recent slot 3 has never been
    /// filled.
    fn swatch_ctx() -> serde_json::Value {
        serde_json::json!({
            "state": { "fill_color": serde_json::Value::Null, "stroke_color": "#000000" },
            "active_document": { "recent_colors": ["ff0000", serde_json::Value::Null] },
            "dialog": { "hex": "" },
        })
    }

    #[test]
    fn colortiers_explicit_none_swatch_paints_white_with_a_diagonal() {
        let ctx = swatch_ctx();
        let (color, explicit_none) = super::swatch_color_bind(&swatch_el("state.fill_color"), &ctx);
        assert!(color.is_empty(), "a None fill resolves to no colour");
        assert!(explicit_none,
                "…and the null MEANS none, so the swatch draws the indicator");
        assert_eq!(super::swatch_face_color(&color, explicit_none), "#fff",
                   "the face is WHITE so the red diagonal reads against it — a \
                    transparent face just shows the panel background through");
        assert_eq!(super::swatch_border(&color, explicit_none, false),
                   super::SwatchBorder::Solid,
                   "an explicit none is a real swatch, not an empty slot");
    }

    #[test]
    fn colortiers_empty_recent_slot_stays_a_placeholder() {
        let ctx = swatch_ctx();
        let (color, explicit_none) =
            super::swatch_color_bind(&swatch_el("active_document.recent_colors.1"), &ctx);
        assert!(color.is_empty());
        assert!(!explicit_none,
                "an unfilled recent slot is a PLACEHOLDER — no diagonal");
        assert_eq!(super::swatch_face_color(&color, explicit_none), "transparent",
                   "and no white face either: the slot is empty, not no-paint");
        assert_eq!(super::swatch_border(&color, explicit_none, false),
                   super::SwatchBorder::Placeholder);
    }

    #[test]
    fn colortiers_cleared_hex_field_is_an_explicit_none() {
        // The second producer of the intentional case: a dialog's hex field
        // cleared to "". `#dialog.hex` means "#" + eval("dialog.hex").
        let ctx = swatch_ctx();
        let (color, explicit_none) = super::swatch_color_bind(&swatch_el("#dialog.hex"), &ctx);
        assert!(color.is_empty());
        assert!(explicit_none, "an empty hex field is no paint, not black");
        assert_eq!(super::swatch_face_color(&color, explicit_none), "#fff");
    }

    #[test]
    fn colortiers_a_real_colour_swatch_is_unaffected() {
        let ctx = swatch_ctx();
        let (color, explicit_none) =
            super::swatch_color_bind(&swatch_el("state.stroke_color"), &ctx);
        assert_eq!(color, "#000000");
        assert!(!explicit_none);
        assert_eq!(super::swatch_face_color(&color, explicit_none), "#000000");
        assert_eq!(super::swatch_border(&color, explicit_none, false),
                   super::SwatchBorder::Solid);
        // A bare hex (how recent_colors stores them) gets its '#'.
        let (bare, _) = super::swatch_color_bind(&swatch_el("active_document.recent_colors.0"), &ctx);
        assert_eq!(bare, "#ff0000");
    }

    #[test]
    fn colortiers_selection_outline_wins_over_both_borders() {
        let ctx = swatch_ctx();
        let (color, explicit_none) = super::swatch_color_bind(&swatch_el("state.fill_color"), &ctx);
        assert_eq!(super::swatch_border(&color, explicit_none, true),
                   super::SwatchBorder::Selected);
        assert_eq!(super::swatch_border("", false, true), super::SwatchBorder::Selected);
    }

    /// An unbound swatch (no `bind.color` at all) is the third no-colour case
    /// and it is a placeholder: nothing declared it as paint.
    #[test]
    fn colortiers_unbound_swatch_is_a_placeholder() {
        let el = serde_json::json!({ "type": "color_swatch" });
        let (color, explicit_none) = super::swatch_color_bind(&el, &swatch_ctx());
        assert!(color.is_empty());
        assert!(!explicit_none);
        assert_eq!(super::swatch_border(&color, explicit_none, false),
                   super::SwatchBorder::Placeholder);
    }

    // The decisions above are only half the render half: something has to turn
    // them into markup. These pin THAT — the style string a tile carries, and
    // the diagonal's own geometry.

    #[test]
    fn colortiers_explicit_none_style_paints_a_white_face() {
        let style = super::swatch_style(
            16, super::swatch_face_color("", true),
            super::swatch_border("", true, false), false, "", "");
        assert!(style.contains("background:#fff;"), "white face, got: {style}");
        assert!(style.contains("border-width:1px; border-style:solid; border-top-color:var(--jas-border,#666); border-right-color:var(--jas-border,#666); border-bottom-color:var(--jas-border,#666); border-left-color:var(--jas-border,#666);"),
                "a real swatch's solid border, got: {style}");
        assert!(style.contains("width:16px;height:16px;"), "got: {style}");
    }

    #[test]
    fn colortiers_placeholder_style_is_transparent_and_dashed() {
        let style = super::swatch_style(
            16, super::swatch_face_color("", false),
            super::swatch_border("", false, false), false, "", "");
        assert!(style.contains("background:transparent;"), "got: {style}");
        assert!(style.contains("border-width:1px; border-style:dashed; border-top-color:var(--jas-border,#555); border-right-color:var(--jas-border,#555); border-bottom-color:var(--jas-border,#555); border-left-color:var(--jas-border,#555);"),
                "an empty slot keeps the dashed placeholder border, got: {style}");
    }

    #[test]
    fn colortiers_hollow_none_ring_is_white() {
        // The Color panel's stroke swatch is hollow: the RING carries the
        // colour, so a no-stroke ring must be white-with-a-diagonal, not
        // invisible.
        let style = super::swatch_style(
            16, super::swatch_face_color("", true),
            super::swatch_border("", true, false), true, "", "");
        assert!(style.contains("border:6px solid #fff;"), "got: {style}");
        assert!(style.contains("background:transparent;"),
                "the hollow centre stays empty, got: {style}");
    }

    #[test]
    fn colortiers_none_diagonal_is_a_red_corner_to_corner_line() {
        let svg = super::NONE_DIAG_SVG;
        assert!(svg.contains("viewBox='0 0 100 100'"), "got: {svg}");
        assert!(svg.contains("x1='0' y1='100' x2='100' y2='0'"),
                "bottom-left to top-right, got: {svg}");
        assert!(svg.contains("stroke='red'"), "got: {svg}");
        // 8 in a 100-unit box is 8%, which is what JasSwift's `noneDiagonal`
        // draws (`max(1, size * 0.08)`). Pinned on both sides.
        assert!(svg.contains("stroke-width='8'"), "8% of the box, got: {svg}");
        assert!(svg.contains("pointer-events:none"),
                "the indicator must not eat the swatch's own clicks, got: {svg}");
    }

    #[test]
    fn cptriage_null_means_none_only_for_nullable_state_colours() {
        assert!(null_color_means_none("state.fill_color"));
        assert!(null_color_means_none("state.stroke_color"));
        assert!(!null_color_means_none("active_document.recent_colors.3"),
                "an empty recent slot is a placeholder, not a None indicator");
        assert!(!null_color_means_none("swatch.color"));
        assert!(!null_color_means_none("stroke_dash_2"),
                "nullable but not a colour");
        assert!(!null_color_means_none("stroke_width"),
                "a colour bind on a non-nullable field means nothing here");
    }

    fn three_tabs() -> AppState {
        let mut st = AppState::new();
        while st.tabs.len() < 3 {
            st.add_tab(crate::workspace::app_state::TabState::new());
        }
        st.active_tab = 0;
        st
    }

    /// The tab strip's x and Cmd-W close through the YAML `close_tab`
    /// (actions.yaml), which asks to save an edited document. Until
    /// 2026-10-15 they called `AppState::close_tab`, which never asks, so an
    /// edited tab closed and its changes were lost.
    #[test]
    fn closing_an_edited_tab_asks_to_save_and_keeps_it() {
        let mut st = three_tabs();
        st.tabs[1].model.with_txn(|m| m.set_document(crate::document::document::Document::default()));
        assert!(st.tabs[1].model.is_modified(), "the control: tab 1 is edited");
        let deferred = request_close_tab(&mut st, 1);
        assert_eq!(st.tabs.len(), 3, "nothing is removed before the person answers");
        assert_eq!(st.active_tab, 1, "the tab being asked about is the one shown");
        let open = deferred.iter().find_map(|e| e.get("open_dialog")).expect("a dialog opens");
        assert_eq!(open["id"], serde_json::json!("save_changes_tab"));
        assert_eq!(open["params"]["index"], serde_json::json!(1), "{open}");
    }

    /// The same while its text is still being typed (row 531): the typing is one
    /// undo step, committed when it ends, and until 2026-12-18 nothing before
    /// that counted as a change, so the tab closed and the text was lost.
    #[test]
    fn closing_a_tab_asks_while_its_text_is_being_typed() {
        use crate::tools::tool::{KeyMods, ToolKind};
        let mut st = three_tabs();
        st.active_tab = 1;
        let tab = &mut st.tabs[1];
        let tool = tab.tools.get_mut(&ToolKind::Type).expect("the Type tool");
        tool.on_press(&mut tab.model, 50.0, 50.0, false, false);
        tool.on_release(&mut tab.model, 50.0, 50.0, false, false);
        tool.on_key_event(&mut tab.model, "a", KeyMods::default());
        assert!(tool.is_editing(), "CONTROL: the typing has not ended");
        let deferred = request_close_tab(&mut st, 1);
        assert_eq!(st.tabs.len(), 3);
        let open = deferred.iter().find_map(|e| e.get("open_dialog")).expect("a dialog opens");
        assert_eq!(open["id"], serde_json::json!("save_changes_tab"));
    }

    /// `remove_tab` (actions.yaml) selects the tab to the LEFT of the one it
    /// removed, else the new first tab: `active_tab = param.index - 1` when
    /// the index is above 0, else 0. The tab removed is the active one, since
    /// `request_close_tab` shows a tab before closing it. Until 2026-10-16
    /// `close_tab` kept the index, so the tab to the RIGHT was selected.
    #[test]
    fn closing_the_active_tab_selects_the_tab_to_its_left() {
        let names = |st: &AppState| -> Vec<String> { st.tabs.iter().map(|t| t.model.filename.clone()).collect() };
        let named = || {
            let mut st = three_tabs();
            for (i, t) in st.tabs.iter_mut().enumerate() {
                t.model.filename = format!("t{i}");
            }
            st
        };
        // The middle tab: its left neighbour, t0, is selected (not t2).
        let mut st = named();
        let _ = request_close_tab(&mut st, 1);
        assert_eq!(names(&st), ["t0", "t2"]);
        assert_eq!(st.tabs[st.active_tab].model.filename, "t0", "the tab to the left");
        // The first tab: nothing to its left, so the new first tab, t1.
        let mut st = named();
        let _ = request_close_tab(&mut st, 0);
        assert_eq!(st.tabs[st.active_tab].model.filename, "t1", "no left neighbour: the new first tab");
        // The last tab: its left neighbour, t1.
        let mut st = named();
        let _ = request_close_tab(&mut st, 2);
        assert_eq!(st.tabs[st.active_tab].model.filename, "t1", "the tab to the left");
        // The control: `remove_tab` on a tab that is NOT shown keeps the
        // shown one shown, whether it sits before or after the removed tab.
        let remove = |st: &mut AppState, i: usize| {
            let params = serde_json::json!({ "index": i });
            dispatch_action_in("remove_tab", params.as_object().unwrap(), None, st);
        };
        let mut st = named();
        st.active_tab = 2;
        remove(&mut st, 0);
        assert_eq!(names(&st), ["t1", "t2"]);
        assert_eq!(st.tabs[st.active_tab].model.filename, "t2", "a tab before the shown one");
        let mut st = named();
        st.active_tab = 0;
        remove(&mut st, 2);
        assert_eq!(st.tabs[st.active_tab].model.filename, "t0", "a tab after the shown one");
    }

    #[test]
    fn closing_an_unedited_tab_removes_it_without_asking() {
        let mut st = three_tabs();
        assert!(!st.tabs[1].model.is_modified());
        let deferred = request_close_tab(&mut st, 1);
        assert_eq!(st.tabs.len(), 2, "tab 1 is removed");
        assert!(deferred.iter().all(|e| e.get("open_dialog").is_none()), "{deferred:?}");
    }

    #[test]
    fn closing_an_unedited_tab_asks_about_that_tab_not_the_active_one() {
        // `close_tab` reads `active_document.is_modified`, so the tab must be
        // made active first: an edited ACTIVE tab must not make an unedited
        // one ask, nor the reverse.
        let mut st = three_tabs();
        st.tabs[0].model.with_txn(|m| m.set_document(crate::document::document::Document::default()));
        let deferred = request_close_tab(&mut st, 2);
        assert_eq!(st.tabs.len(), 2, "unedited tab 2 is removed");
        assert!(deferred.iter().all(|e| e.get("open_dialog").is_none()), "{deferred:?}");
        assert!(st.tabs[0].model.is_modified(), "the edited tab is still there");
    }

    /// `AppState::close_tab` closes without asking, so the only caller is the
    /// `remove_tab` intercept (the spec's no-prompt close). Every surface goes
    /// through [`request_close_tab`]. Derived by walking `src/`, so a new file
    /// that calls it is seen.
    #[test]
    fn only_remove_tab_closes_a_tab_without_asking() {
        // Paths compare by COMPONENT (`Path::ends_with`), never as text: a
        // Windows path prints `\`, and a text match read the intercept as
        // missing on the Windows lane (2026-10-15).
        fn walk(dir: &std::path::Path, out: &mut Vec<(std::path::PathBuf, usize)>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    let text = std::fs::read_to_string(&p).unwrap();
                    let n = text.matches(".close_tab(").count();
                    if n > 0 {
                        out.push((p.clone(), n));
                    }
                }
            }
        }
        let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
        let mut sites = vec![];
        walk(root, &mut sites);
        let renderer = std::path::Path::new("interpreter").join("renderer.rs");
        let this = sites.iter().find(|(p, _)| p.ends_with(&renderer));
        // renderer.rs: the intercept, plus this test's own needle and doc.
        assert!(this.is_some(), "the control: the intercept is found ({sites:?})");
        let others: Vec<_> = sites.iter().filter(|(p, _)| !p.ends_with(&renderer)).collect();
        assert!(others.is_empty(), "a surface closes a tab without asking: {others:?}");
        let src = std::fs::read_to_string(root.join("interpreter/renderer.rs")).unwrap();
        let calls = src.lines().filter(|l| l.trim_start().starts_with("st.close_tab(")).count();
        assert_eq!(calls, 1, "renderer.rs calls it once, in the remove_tab intercept");
    }

    #[test]
    fn closing_a_tab_that_does_not_exist_does_nothing() {
        let mut st = three_tabs();
        assert!(request_close_tab(&mut st, 7).is_empty());
        assert_eq!((st.tabs.len(), st.active_tab), (3, 0));
    }

    #[test]
    fn discard_removes_the_tab_the_dialog_asked_about() {
        // Save Changes' Discard (design 2026-10-14 §10): its action closes the
        // dialog and dispatches `remove_tab`, which the web runs natively as
        // `AppState::close_tab` (close without prompting).
        let mut st = AppState::new();
        while st.tabs.len() < 3 {
            st.add_tab(crate::workspace::app_state::TabState::new());
        }
        let mut params = serde_json::Map::new();
        params.insert("index".into(), serde_json::json!(1));
        let deferred = dispatch_action("discard_and_close_tab", &params, &mut st);
        assert_eq!(st.tabs.len(), 2, "tab 1 is removed");
        assert!(deferred.iter().any(|e| e.get("close_dialog").is_some()), "the dialog closes: {deferred:?}");
    }

    /// Panel menu > Use Preview Bounds is a TOGGLE: `not
    /// state.align_use_preview_bounds`. The action context must carry the
    /// flag, or `not null` reads true every time and a second press cannot
    /// turn it off (the 10-13 bank: absent from `build_appstate_ctx`).
    #[test]
    fn toggle_use_preview_bounds_turns_on_and_back_off() {
        let mut st = AppState::new();
        assert!(!st.align_panel.use_preview_bounds, "starts off");
        let none = serde_json::Map::new();
        dispatch_action("toggle_use_preview_bounds", &none, &mut st);
        assert!(st.align_panel.use_preview_bounds, "the first press turns it on");
        dispatch_action("toggle_use_preview_bounds", &none, &mut st);
        assert!(!st.align_panel.use_preview_bounds, "the second press turns it off");
    }

    // ── The web's nested dialog (the reference's `test_nested_dialogs.py`):
    // the deferral resolves `result_to` and the close `result`, and the
    // dialog signal's helpers nest over and return to the parent. ──

    fn nested_picker_ok() -> Vec<serde_json::Value> {
        fn find(n: &serde_json::Value) -> Option<&serde_json::Value> {
            if n["type"] == "button" && n["label"] == "OK" { return Some(n); }
            match n {
                serde_json::Value::Object(m) => m.values().find_map(find),
                serde_json::Value::Array(a) => a.iter().find_map(find),
                _ => None,
            }
        }
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        let ok = find(&ws.dialog("color_picker").unwrap()["content"]).expect("the picker's OK").clone();
        let click = ok["behavior"].as_array().unwrap().iter().find(|b| b["event"] == "click").unwrap().clone();
        click["effects"].as_array().unwrap().clone()
    }

    #[test]
    fn web_nested_picker_ok_defers_its_result_and_leaves_the_app_colours() {
        let mut st = AppState::new();
        let before = (format!("{:?}", st.app_default_fill), format!("{:?}", st.app_default_stroke));
        let ctx = serde_json::json!({
            "dialog": {"color": "#ff0000"},
            "param": {"target": "dialog.color"},
        });
        let deferred = run_yaml_effects(&nested_picker_ok(), &ctx, &mut st);
        let close = deferred.iter().find_map(|e| e.get("close_dialog")).expect("OK closes");
        assert_eq!(close["result"], "#ff0000", "{deferred:?}");
        assert_eq!((format!("{:?}", st.app_default_fill), format!("{:?}", st.app_default_stroke)), before,
                   "a dialog-field target writes no app colour");
    }

    #[test]
    fn web_nested_open_resolves_result_to_in_the_openers_scope() {
        let mut st = AppState::new();
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        let effects = ws.data()["actions"]["open_color_picker"]["effects"].as_array().unwrap().clone();
        let ctx = serde_json::json!({"param": {"target": "dialog.color", "color": "#4a90d9"}});
        let deferred = run_yaml_effects(&effects, &ctx, &mut st);
        let od = deferred.iter().find_map(|e| e.get("open_dialog")).expect("opens the picker");
        assert_eq!(od["result_to"], "dialog.color", "{od}");
        assert_eq!(od["params"]["color"], "#4a90d9");
    }

    #[test]
    fn web_nested_dialog_returns_to_its_parent_with_the_result() {
        use super::super::dialog_view::DialogState;
        let mk = |id: &str| DialogState {
            id: id.into(), state: Default::default(), params: Default::default(), anchor: None,
            props: Default::default(), parent: None, result_to: None,
        };
        let mut parent = mk("layer_options");
        parent.state.insert("name".into(), serde_json::json!("Edited"));
        let mut child = mk("color_picker");
        crate::interpreter::dialog_view::nest_over(&mut child, parent.clone(), Some("dialog.color"));
        assert_eq!(child.result_to.as_deref(), Some("color"));
        let back = crate::interpreter::dialog_view::return_to_parent(child.clone(), Some(serde_json::json!("#ff0000")))
            .expect("returns to the parent");
        assert_eq!(back.id, "layer_options");
        assert_eq!(back.state["name"], "Edited");
        assert_eq!(back.state["color"], "#ff0000");
        // Cancel: no result, the parent unchanged.
        let back = crate::interpreter::dialog_view::return_to_parent(child, None).unwrap();
        assert!(!back.state.contains_key("color"));
        // A target that is not a dialog field does not nest.
        let mut lone = mk("color_picker");
        crate::interpreter::dialog_view::nest_over(&mut lone, parent, Some("fill"));
        assert!(lone.parent.is_none());
        assert!(crate::interpreter::dialog_view::return_to_parent(lone, None).is_none());
    }
}

/// The web Layers tree's keys run the panel's `keyboard:` rows (STATUS-jas
/// item 8 class L, step 2b): `layers_tree_key` resolves a chord against
/// layers.yaml's rows and dispatches the result, so the tree's native key arms
/// are no longer a second copy of the YAML.
#[cfg(test)]
mod layers_tree_key_tests {
    use super::layers_tree_key;
    use crate::workspace::app_state::{AppState, TabState};
    use crate::workspace::resolve_key::KeyChord;

    /// multi_layer.svg: rows, top first, [1] [1,0] [0] [0,0].
    fn two_layers() -> AppState {
        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        let svg = std::fs::read_to_string("../test_fixtures/svg/multi_layer.svg").expect("fixture");
        let doc = crate::geometry::svg::svg_to_document(&svg);
        assert_eq!(doc.layers.len(), 2, "positive control: two layers");
        st.tabs[st.active_tab].model.set_document_for_test(doc);
        st
    }

    fn key(name: &str) -> KeyChord { KeyChord::new(name, false, false, false, false) }

    #[test]
    fn down_moves_the_selection_and_the_target_layer() {
        let mut st = two_layers();
        st.panel_selections_mut().unwrap().layers = vec![vec![1]];
        assert!(layers_tree_key(&mut st, &key("ArrowDown")).is_some(), "a row resolved");
        assert_eq!(st.layers_panel_selection(), &[vec![1, 0]]);
        assert_eq!(st.tab().unwrap().model.document().selected_layer, 1);
    }

    #[test]
    fn up_with_nothing_selected_selects_the_last_row() {
        let mut st = two_layers();
        st.panel_selections_mut().unwrap().layers.clear();
        assert!(layers_tree_key(&mut st, &key("ArrowUp")).is_some());
        assert_eq!(st.layers_panel_selection(), &[vec![0, 0]]);
    }

    #[test]
    fn f2_starts_the_rename_of_the_one_selected_row() {
        let mut st = two_layers();
        st.panel_selections_mut().unwrap().layers = vec![vec![1, 0]];
        assert!(layers_tree_key(&mut st, &key("F2")).is_some());
        assert_eq!(st.layers_renaming(), Some(vec![1, 0]));
    }

    #[test]
    fn escape_pops_one_isolation_level() {
        let mut st = two_layers();
        st.panel_selections_mut().unwrap().layers = vec![vec![1]];
        st.isolation_stack_mut().expect("a tab").push(vec![1]);
        assert!(layers_tree_key(&mut st, &key("Escape")).is_some());
        assert!(st.isolation_stack().is_empty());
    }

    #[test]
    fn an_unbound_key_is_left_to_the_host() {
        let mut st = two_layers();
        st.panel_selections_mut().unwrap().layers = vec![vec![1]];
        assert!(layers_tree_key(&mut st, &key("X")).is_none());
        assert_eq!(st.layers_panel_selection(), &[vec![1]], "nothing moved");
    }

    #[test]
    fn ctrl_a_selects_every_visible_row() {
        // `layers_select_all` runs its YAML now; the native Ctrl/Command+A arm
        // that collected every element path is gone.
        let mut st = two_layers();
        st.panel_selections_mut().unwrap().layers = vec![vec![1]];
        let ctrl_a = KeyChord::new("a", true, false, false, false);
        assert!(layers_tree_key(&mut st, &ctrl_a).is_some(), "the Ctrl+A row resolved");
        assert_eq!(st.layers_panel_selection(), &[vec![1], vec![1, 0], vec![0], vec![0, 0]]);
    }

    #[test]
    fn ctrl_a_in_isolation_selects_only_the_isolated_subtree() {
        let mut st = two_layers();
        st.panel_selections_mut().unwrap().layers = vec![vec![1]];
        st.isolation_stack_mut().expect("a tab").push(vec![1]);
        let ctrl_a = KeyChord::new("a", true, false, false, false);
        assert!(layers_tree_key(&mut st, &ctrl_a).is_some());
        assert_eq!(st.layers_panel_selection(), &[vec![1, 0]]);
    }
    /// Row 214: every drivable `set_panel_state` writer (its value a `param.`
    /// or a `not panel.` flip), dispatched on the web, is visible in the panel
    /// body's render scope, or else in the panel-menu scope with no body reader.
    /// The case list is CHECKED against actions.yaml: a new drivable writer reds
    /// this test until it is added (construction, not memory). One writer is
    /// body-UNCHANGED by design, named with its reason: `set_layers_search`
    /// (the web draws the search field natively from `AppState`; measured live,
    /// its text holds). It is asserted visible in the menu scope instead.
    /// (`toggle_snap_to_glyph_visible` was the second until row 215 gave the
    /// key a body reader, the Snap to Glyph section's `visible`.)
    #[test]
    fn every_drivable_panel_state_writer_is_visible_where_it_is_read() {
        use serde_json::json;
        let cases: Vec<(&str, serde_json::Value, &str, &str)> = vec![
            ("set_color_panel_mode", json!({"mode": "cmyk"}), "color", "mode"),
            ("set_swatch_thumbnail_size", json!({"size": "large"}), "swatches", "thumbnail_size"),
            ("set_stroke_cap", json!({"cap": "round"}), "stroke", "cap"),
            ("set_stroke_join", json!({"join": "bevel"}), "stroke", "join"),
            ("set_stroke_align", json!({"align": "outside"}), "stroke", "align_stroke"),
            ("set_arrow_align", json!({"align": "center_at_end"}), "stroke", "arrow_align"),
            ("set_stroke_profile", json!({"profile": "taper_both"}), "stroke", "profile"),
            ("set_layers_search", json!({"query": "fore"}), "layers", "search_query"),
            ("set_align_to", json!({"target": "artboard"}), "align", "align_to"),
            ("rename_artboard", json!({"artboard_id": "ab_x"}), "artboards", "renaming_artboard"),
            ("set_artboard_reference_point", json!({"anchor": "top_left"}), "artboards", "reference_point"),
            ("set_brush_view_mode", json!({"view_mode": "list"}), "brushes", "view_mode"),
            ("set_brush_thumbnail_size", json!({"size": "large"}), "brushes", "thumbnail_size"),
            ("symbols_panel_select", json!({"symbol_id": "sym_x"}), "symbols", "selected_symbol"),
            ("concepts_panel_select", json!({"concept_id": "con_x"}), "concepts", "selected_concept"),
            ("toggle_opacity_thumbnails", json!({}), "opacity", "thumbnails_hidden"),
            ("toggle_opacity_slider", json!({}), "opacity", "slider_shown"),
            ("toggle_opacity_options", json!({}), "opacity", "options_shown"),
            ("toggle_new_masks_clipping", json!({}), "opacity", "new_masks_clipping"),
            ("toggle_new_masks_inverted", json!({}), "opacity", "new_masks_inverted"),
            ("toggle_all_caps", json!({}), "character", "all_caps"),
            ("toggle_small_caps", json!({}), "character", "small_caps"),
            ("toggle_superscript", json!({}), "character", "superscript"),
            ("toggle_subscript", json!({}), "character", "subscript"),
            ("toggle_snap_to_glyph_visible", json!({}), "character", "snap_to_glyph_visible"),
            ("toggle_dashed_line", json!({}), "stroke", "dashed"),
            ("toggle_link_arrowhead_scale", json!({}), "stroke", "link_arrowhead_scale"),
            ("flip_stroke_profile", json!({}), "stroke", "profile_flipped"),
            ("toggle_use_preview_bounds", json!({}), "align", "use_preview_bounds"),
        ];
        // The population, from the bundle: every action with a set_panel_state
        // effect whose value is `param.<p>` or `not panel.<k>`.
        let ws = crate::interpreter::workspace::Workspace::load().expect("the bundle");
        let mut drivable: Vec<String> = Vec::new();
        for (name, a) in ws.actions().as_object().expect("actions") {
            for e in a["effects"].as_array().into_iter().flatten() {
                let v = e["set_panel_state"]["value"].as_str().unwrap_or("");
                if v.starts_with("param.") || v.starts_with("not panel.") {
                    drivable.push(name.clone());
                }
            }
        }
        drivable.sort();
        drivable.dedup();
        let listed: std::collections::BTreeSet<&str> = cases.iter().map(|c| c.0).collect();
        // Writers whose `param.` value cannot be driven by a literal: the
        // gradient library id needs a loaded library (read by its own arms).
        let excused = ["set_gradient_active_library"];
        let missing: Vec<&String> = drivable.iter()
            .filter(|n| !listed.contains(n.as_str()) && !excused.contains(&n.as_str())).collect();
        assert!(missing.is_empty(), "drivable writers not in this census: {missing:?}");
        assert!(drivable.len() >= cases.len(), "CONTROL: the bundle census found {} writers", drivable.len());
        let menu_only = ["set_layers_search"];
        let mut report = Vec::new();
        let mut bad = Vec::new();
        for (action, params, panel, key) in cases {
            let mut st = two_layers();
            let cid = format!("{panel}_panel_content");
            let before = crate::workspace::dock_panel::panel_body_eval_ctx_for(&st, &cid).unwrap()["panel"][key].clone();
            let p = params.as_object().unwrap().clone();
            let _ = super::dispatch_action(action, &p, &mut st);
            let after = crate::workspace::dock_panel::panel_body_eval_ctx_for(&st, &cid).unwrap()["panel"][key].clone();
            let want = params.as_object().unwrap().values().next().cloned()
                .unwrap_or_else(|| json!(!before.as_bool().unwrap_or(false)));
            let verdict = if after == want { "CARRIED" } else if after == before { "UNCHANGED" } else { "OTHER" };
            let menu = crate::panels::panel_menu::panel_menu_ctx(&cid, &st)["panel"][key].clone();
            report.push(format!("{verdict} {action}: body {before}->{after}, menu {menu}, want {want}"));
            let ok = if menu_only.contains(&action) { verdict == "UNCHANGED" && menu == want }
                     else { verdict == "CARRIED" };
            if !ok { bad.push(action); }
        }
        assert!(bad.is_empty(), "not visible where read: {bad:?}\n{}", report.join("\n"));
    }

    /// Row 212: the Concepts panel body's render scope carries the
    /// panel-selected concept, which is APP-held (`AppState::concepts_selected`,
    /// written by the select action), never the panel table. Without it the
    /// row highlight and the Place Instance button's `disabled` read the
    /// declared default `null` on the web. The census that found it
    /// (11-22) drove each app-held key a panel YAML reads, at a non-default
    /// value: Symbols, Artboards and Swatches already carried theirs; Layers'
    /// keys read defaults but the web draws those widgets natively from
    /// `AppState` (measured live: the filter's checks and the search text hold).
    #[test]
    fn the_concepts_render_scope_carries_the_panel_selected_concept() {
        let mut st = two_layers();
        let ctl = crate::workspace::dock_panel::panel_body_eval_ctx_for(&st, "concepts_panel_content").unwrap();
        assert_eq!(ctl["panel"]["selected_concept"], serde_json::Value::Null, "CONTROL: nothing selected");
        st.concepts_selected = Some("con_x".into());
        let ctx = crate::workspace::dock_panel::panel_body_eval_ctx_for(&st, "concepts_panel_content").unwrap();
        assert_eq!(ctx["panel"]["selected_concept"], serde_json::json!("con_x"),
                   "the render scope does not see the app-held selection");
        assert!(crate::interpreter::menu_state::eval_bool("panel.selected_concept != null", &ctx),
                "Place Instance's enabled_when reads false with a concept selected");
    }

    /// Row 210, the web twin: the Layers panel BODY's render scope (the one
    /// the dock evaluates `lp_breadcrumb`'s `visible` in) must carry the
    /// model-held isolation stack, or the declared breadcrumb never shows.
    #[test]
    fn the_layers_render_scope_carries_the_model_held_isolation_stack() {
        let mut st = two_layers();
        let ctl = crate::workspace::dock_panel::panel_body_eval_ctx_for(&st, "layers_panel_content")
            .expect("the workspace loads");
        assert_eq!(ctl["panel"]["isolation_stack"], serde_json::json!([]), "CONTROL: not isolated");
        assert!(!crate::interpreter::menu_state::eval_bool("panel.isolation_stack.length > 0", &ctl));
        st.isolation_stack_mut().expect("a tab").push(vec![1]);
        let ctx = crate::workspace::dock_panel::panel_body_eval_ctx_for(&st, "layers_panel_content")
            .expect("the workspace loads");
        eprintln!("row210 web render scope: panel.isolation_stack = {}", ctx["panel"]["isolation_stack"]);
        assert_eq!(ctx["panel"]["isolation_stack"], serde_json::json!([{"__path__": [1]}]),
                   "the render scope does not see the model's stack");
        assert!(crate::interpreter::menu_state::eval_bool("panel.isolation_stack.length > 0", &ctx),
                "lp_breadcrumb's visible reads false in isolation");
        // Its segments: one row per level, resolved in the same scope.
        let seg = "tree_rows_at(active_document.element_tree, panel.isolation_stack).length";
        assert!(crate::interpreter::menu_state::eval_bool(&format!("{seg} == 1"), &ctx),
                "the breadcrumb's segment source does not resolve one row for one level");
        assert!(crate::interpreter::menu_state::eval_bool(&format!("{seg} == 0"), &ctl), "CONTROL");
    }
}


#[cfg(test)]
mod layers_row_menu_tests {
    use super::{layers_row_menu, layers_row_secondary_press, RowMenuEntry};

    /// `lp_tree` as the workspace declares it, and a scope with the shared
    /// element_tree fixture's first case as `active_document.element_tree`
    /// (rows [1] Front, [0] Back, [0,1] G, [0,1,0] a leaf) and the panel's
    /// declared defaults.
    fn holder_and_ctx(isolated: bool) -> (serde_json::Value, serde_json::Value) {
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace loads");
        fn find(n: &serde_json::Value) -> Option<serde_json::Value> {
            if n.get("id").and_then(|v| v.as_str()) == Some("lp_tree") {
                return Some(n.clone());
            }
            match n {
                serde_json::Value::Object(m) => m.values().find_map(find),
                serde_json::Value::Array(a) => a.iter().find_map(find),
                _ => None,
            }
        }
        let holder = find(&ws.panel("layers_panel_content").expect("layers panel")["content"]).expect("lp_tree");
        let raw = include_str!(concat!("../../../test_fixtures/", "layers/element_tree.json"));
        let fixture: serde_json::Value = serde_json::from_str(raw).unwrap();
        let rows = fixture["cases"][0]["expected"].clone();
        let mut panel: serde_json::Map<String, serde_json::Value> =
            ws.panel_state_defaults("layers_panel_content").into_iter().collect();
        if isolated {
            panel.insert("isolation_stack".into(), serde_json::json!([[0]]));
        }
        let ctx = serde_json::json!({"panel": panel, "active_document": {"element_tree": rows}});
        (holder, ctx)
    }

    fn item<'a>(es: &'a [RowMenuEntry], label: &str) -> Option<&'a RowMenuEntry> {
        es.iter().find(|e| matches!(e, RowMenuEntry::Item { label: l, .. } if l == label))
    }

    fn labels(es: &[RowMenuEntry]) -> Vec<String> {
        es.iter().map(|e| match e {
            RowMenuEntry::Separator => "-".to_string(),
            RowMenuEntry::Item { label, .. } => label.clone(),
        }).collect()
    }

    /// Row 261 (row 257's web half): the web's right-click runs the row's
    /// `secondary_press` from layers.yaml on its own AppState, as every other
    /// shell sends it; the shell no longer decides. An unselected row becomes
    /// the sole selection; a press inside a selection keeps it whole.
    #[test]
    fn a_secondary_press_runs_the_rows_yaml_rule_on_app_state() {
        let (holder, mut ctx) = holder_and_ctx(false);
        let mut st = crate::workspace::app_state::AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(crate::workspace::app_state::TabState::new());
            st.active_tab = 0;
        }
        let set = |ctx: &mut serde_json::Value, st: &mut crate::workspace::app_state::AppState, sel: &[Vec<usize>]| {
            st.panel_selections_mut().unwrap().layers = sel.to_vec();
            ctx["panel"]["layers_panel_selection"] = serde_json::Value::Array(
                sel.iter().map(|p| serde_json::json!({"__path__": p})).collect());
        };
        set(&mut ctx, &mut st, &[vec![1]]);
        assert!(layers_row_secondary_press(&holder, &ctx, &[0], &mut st).is_some(), "row [0] is a row");
        assert_eq!(st.layers_panel_selection(), &[vec![0]], "an unselected row becomes the sole selection");
        set(&mut ctx, &mut st, &[vec![1], vec![0]]);
        layers_row_secondary_press(&holder, &ctx, &[0], &mut st);
        assert_eq!(st.layers_panel_selection(), &[vec![1], vec![0]], "a press inside the selection keeps it whole");
        assert!(layers_row_secondary_press(&holder, &ctx, &[7], &mut st).is_none(), "a path that is no row sends nothing");
    }

    #[test]
    fn the_row_menu_is_the_yamls_menu_in_the_rows_scope() {
        let (holder, ctx) = holder_and_ctx(false);
        let (es, _) = layers_row_menu(&holder, &ctx, &[0]).expect("row [0] has a menu");
        assert_eq!(labels(&es), ["Options for Layer...", "Duplicate", "Delete Selection", "-",
                                 "Enter Isolation Mode", "-", "Flatten Artwork", "Collect in New Layer"]);
        // The row is bound as `node`: a layer row enables the layer-only item
        // (an unbound node disables it everywhere), a group row does not.
        assert!(matches!(item(&es, "Options for Layer..."), Some(RowMenuEntry::Item { enabled: true, .. })), "{es:?}");
        let (group, _) = layers_row_menu(&holder, &ctx, &[0, 1]).expect("row [0,1] has a menu");
        assert!(matches!(item(&group, "Options for Layer..."), Some(RowMenuEntry::Item { enabled: false, .. })), "{group:?}");
        // The params are resolved in the row's scope: the isolation item names THIS row.
        match item(&group, "Enter Isolation Mode") {
            Some(RowMenuEntry::Item { action, params, .. }) => {
                assert_eq!(action, "enter_isolation_mode");
                assert!(params.get("container_id").and_then(|v| v.as_str()).is_some_and(|c| c.contains('0') && c.contains('1')),
                        "the row's own path: {params:?}");
            }
            other => panic!("no isolation item: {other:?}"),
        }
    }

    #[test]
    fn the_isolation_item_follows_the_isolation_stack() {
        let (holder, ctx) = holder_and_ctx(true);
        let (es, _) = layers_row_menu(&holder, &ctx, &[0, 1]).expect("row [0,1] has a menu");
        match item(&es, "Exit Isolation Mode") {
            Some(RowMenuEntry::Item { action, enabled, .. }) => {
                assert_eq!(action, "exit_isolation_mode");
                assert!(*enabled);
            }
            other => panic!("no Exit item while isolated: {other:?} in {es:?}"),
        }
    }

    #[test]
    fn a_row_that_is_not_in_the_tree_has_no_menu() {
        let (holder, ctx) = holder_and_ctx(false);
        assert!(layers_row_menu(&holder, &ctx, &[7]).is_none());
    }
}

#[cfg(test)]
mod number_display_tests {
    use super::*;

    /// Row 183: the number text, and the render showing it rather than the raw
    /// float (the render itself is a wasm DOM node; its body is read instead).
    #[test]
    fn a_number_input_shows_its_number_without_float_noise() {
        assert_eq!(number_input_text(15.999975000000001), "16");
        assert_eq!(number_input_text(14.399999999999999), "14.4");
        assert_eq!(number_input_text(100.0), "100");
        assert_eq!(number_input_text(0.125), "0.125");
        let src = include_str!("renderer.rs");
        let at = src.find("fn render_number_input").expect("the render");
        let end = at + 3 + src[at + 3..].find("\nfn ").expect("its end");
        let body = &src[at..end];
        assert_eq!(body.matches(r#"value: "{shown}""#).count(), 2,
                   "both branches show the formatted text");
        assert!(!body.contains(r#"value: "{value}""#), "a branch shows the raw float");
    }
}

#[cfg(test)]
mod text_entry_tests {
    //! Row 179: a `text_input`'s declared `keydown` and `blur` behaviors run on
    //! the generic route (WIDGET_EVENTS.md, "Typing in a text field": the
    //! field's text is `event.value`, and `event.key` names the key on
    //! `keydown`; no bind is written). The Artboards rename field reached them
    //! only through an id check that filled the params by hand. These arms
    //! drive the YAML's own node through [`run_text_entry_behavior`].
    use super::*;

    fn find<'a>(v: &'a serde_json::Value, id: &str) -> Option<&'a serde_json::Value> {
        if v.get("id").and_then(|x| x.as_str()) == Some(id) {
            return Some(v);
        }
        match v {
            serde_json::Value::Object(o) => o.values().find_map(|c| find(c, id)),
            serde_json::Value::Array(a) => a.iter().find_map(|c| find(c, id)),
            _ => None,
        }
    }

    fn rename_field() -> serde_json::Value {
        let ws = crate::interpreter::workspace::Workspace::load().expect("the workspace loads");
        find(ws.panel("artboards_panel_content").expect("the Artboards panel"), "ap_name_edit")
            .expect("artboards.yaml declares ap_name_edit").clone()
    }

    /// An app with one document, the row's artboard being renamed.
    fn renaming() -> (crate::workspace::app_state::AppState, String, serde_json::Value) {
        let mut st = crate::workspace::app_state::AppState::new();
        st.add_tab(crate::workspace::app_state::TabState::new());
        let ab = st.tabs[st.active_tab].model.document().artboards.first()
            .expect("a new document has an artboard").clone();
        st.panel_view_mut().unwrap().artboards_renaming = Some(ab.id.clone());
        let ctx = serde_json::json!({
            "ab": {"id": ab.id, "name": ab.name},
            "panel": {"renaming_artboard": ab.id},
        });
        (st, ab.id, ctx)
    }

    fn name_of(st: &crate::workspace::app_state::AppState, id: &str) -> String {
        st.tabs[st.active_tab].model.document().artboards.iter()
            .find(|a| a.id == id).map(|a| a.name.clone()).expect("the artboard")
    }

    #[test]
    fn enter_confirms_the_rename_with_the_fields_text() {
        let (mut st, id, ctx) = renaming();
        let before = name_of(&st, &id);
        assert_ne!(before, "Cover", "the control: the name is not already the new one");
        run_text_entry_behavior(&rename_field(), "Cover", Some("Enter"), &ctx, &mut st, "keydown");
        assert_eq!(name_of(&st, &id), "Cover");
    }

    #[test]
    fn escape_cancels_and_another_key_does_nothing() {
        let (mut st, id, ctx) = renaming();
        let before = name_of(&st, &id);
        run_text_entry_behavior(&rename_field(), "Cov", Some("v"), &ctx, &mut st, "keydown");
        assert_eq!(name_of(&st, &id), before, "a letter is not Enter");
        assert_eq!(st.artboards_renaming().as_deref(), Some(id.as_str()), "and the field stays open");
        run_text_entry_behavior(&rename_field(), "Cov", Some("Escape"), &ctx, &mut st, "keydown");
        assert_eq!(name_of(&st, &id), before, "Escape writes no name");
        assert_eq!(st.artboards_renaming(), None, "and closes the field");
    }

    #[test]
    fn blur_confirms_only_while_the_row_is_renaming() {
        let (mut st, id, ctx) = renaming();
        run_text_entry_behavior(&rename_field(), "Back", None, &ctx, &mut st, "blur");
        assert_eq!(name_of(&st, &id), "Back", "a blur while renaming confirms");
        // A blur after Enter finds the row no longer renaming (artboards.yaml).
        let mut closed = ctx.clone();
        closed["panel"]["renaming_artboard"] = serde_json::Value::Null;
        run_text_entry_behavior(&rename_field(), "Late", None, &closed, &mut st, "blur");
        assert_eq!(name_of(&st, &id), "Back", "a blur on a closed field does nothing");
    }

    /// A BARE `id == "<literal>"`: the widget-id shape, not a field compare
    /// like `a.id == "ab2"` (a `.` or an identifier character before `id`).
    fn keys_on_a_widget_id(line: &str) -> bool {
        let needle = "id == \"";
        line.match_indices(needle).any(|(at, _)| {
            line[..at].chars().next_back()
                .map_or(true, |c| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
        })
    }

    /// The renderer keys no behavior on a widget's id: the rule is what the
    /// widget DECLARES. Read from the source, so an id check added later reds.
    #[test]
    fn the_renderer_keys_no_behavior_on_a_widget_id() {
        // The instrument first: the removed intercept's own line is caught,
        // and a field compare is not.
        assert!(keys_on_a_widget_id(
            r#"    let is_artboard_rename = panel_kind == Some(PanelKind::Artboards) && id == "ap_name_edit";"#));
        assert!(!keys_on_a_widget_id(r#"find(|a| a.id == "ab2")"#));
        assert!(!keys_on_a_widget_id(r#"if layer_id == "x""#));
        let src = include_str!("renderer.rs");
        let body = &src[..src.find("mod text_entry_tests").expect("this module")];
        assert!(body.lines().count() > 10_000, "read only part of renderer.rs");
        let hits: Vec<&str> = body.lines().filter(|l| keys_on_a_widget_id(l)).collect();
        assert!(hits.is_empty(), "id-keyed checks in renderer.rs: {hits:#?}");
    }
}

/// Row 66 (2): a slider in a row must be able to shrink below the browser's
/// intrinsic range width (129 px in Chrome). With CSS's default `min-width:auto`
/// it could not, so the Color panel's H/S/B row (172.5 px wide) laid out about
/// 216 px of children and pushed its 64-px number inputs 22 px past the dock.
#[cfg(test)]
mod slider_shrink_tests {
    use super::slider_style;

    #[test]
    fn a_slider_can_shrink_below_its_intrinsic_width() {
        let s = slider_style("");
        let decls: Vec<(&str, &str)> = s.split(';').filter_map(|d| d.split_once(':')).map(|(k, v)| (k.trim(), v.trim())).collect();
        assert!(decls.contains(&("min-width", "0")), "{s}");
        assert!(decls.contains(&("flex", "1")), "{s}");
    }

    #[test]
    fn a_declared_style_still_comes_last() {
        assert!(slider_style("opacity:0.5;").ends_with("opacity:0.5;"));
    }
}

/// Row 66 (3): a dropdown or a number input never draws wider than the box
/// that holds it. On main the Stroke panel's arrowhead dropdowns drew 111 px
/// in 70-px Path B cells and `distribute_spacing_value` 135 px in a 103-px
/// cell; each cell's `overflow:hidden` cut off the control's right edge.
#[cfg(test)]
mod control_fits_cell_tests {
    use super::{number_input_style, select_style};

    fn has(s: &str, k: &str, v: &str) -> bool {
        s.split(';').filter_map(|d| d.split_once(':')).any(|(a, b)| a.trim() == k && b.trim() == v)
    }

    #[test]
    fn a_dropdown_never_draws_wider_than_its_box() {
        let s = select_style("");
        assert!(has(&s, "max-width", "100%") && has(&s, "box-sizing", "border-box"), "{s}");
    }

    #[test]
    fn a_number_input_never_draws_wider_than_its_box() {
        let s = number_input_style("width:135px;");
        assert!(has(&s, "max-width", "100%") && has(&s, "box-sizing", "border-box"), "{s}");
        assert!(s.ends_with("width:135px;"), "the declared width still comes last: {s}");
    }
}

/// Rows 645 and 647: what the running app showed in the Gradient panel. The
/// size menu changed nothing (the tile read the raw text of its template), and
/// the Type and Stroke buttons stood in a column (a cell lost `layout: row`).
#[cfg(test)]
mod tile_and_cell_tests {
    use super::{container_flow, gradient_tile_px, leaf_cell_class, swatch_px};
    use serde_json::{json, Value};

    /// Every node of the shipped panels that `keep` takes, in any depth.
    fn shipped(keep: &dyn Fn(&Value) -> bool) -> Vec<Value> {
        fn walk(v: &Value, keep: &dyn Fn(&Value) -> bool, out: &mut Vec<Value>) {
            if keep(v) { out.push(v.clone()); }
            match v {
                Value::Object(m) => m.values().for_each(|c| walk(c, keep, out)),
                Value::Array(a) => a.iter().for_each(|c| walk(c, keep, out)),
                _ => {}
            }
        }
        let ws = crate::interpreter::workspace::Workspace::load().unwrap();
        let mut out = Vec::new();
        for p in ["gradient_panel_content", "swatches_panel_content", "magic_wand_panel_content", "paragraph_panel_content"] {
            walk(ws.panel(p).unwrap(), keep, &mut out);
        }
        out
    }

    #[test]
    fn the_shipped_tiles_take_the_size_the_menu_names() {
        let tiles = shipped(&|v| v["type"] == "gradient_tile");
        let swatches = shipped(&|v| v["type"] == "color_swatch" && v["size"].is_string());
        assert_eq!((tiles.len(), swatches.len()), (1, 1), "the two tiles that name a size");
        for (name, px) in [("small", 16), ("medium", 32), ("large", 64)] {
            let ctx = json!({"panel": {"thumbnail_size": name}});
            assert_eq!((gradient_tile_px(&tiles[0], &ctx), swatch_px(&swatches[0], &ctx)), (px, px as u64), "{name}");
        }
    }

    #[test]
    fn a_tile_that_names_no_size_keeps_its_own() {
        let none = json!({});
        assert_eq!(gradient_tile_px(&json!({"type": "gradient_tile"}), &none), 64);
        assert_eq!(swatch_px(&json!({"type": "color_swatch"}), &none), 16);
        assert_eq!(swatch_px(&json!({"type": "color_swatch", "style": {"size": 20}}), &none), 20);
        assert_eq!(swatch_px(&json!({"type": "color_swatch", "size": "medium", "style": {"size": 20}}), &none), 32);
    }

    #[test]
    fn a_leaf_in_a_row_stands_in_its_column() {
        let rows = shipped(&|v| v["type"] == "row");
        let mut cells = 0;
        for row in &rows {
            for child in row["children"].as_array().into_iter().flatten() {
                let leaf = !matches!(child["type"].as_str(), Some("container" | "row" | "col") | None);
                let want = child["col"].as_u64().filter(|_| leaf).map(|n| format!("col-{n}"));
                cells += usize::from(want.is_some());
                assert_eq!(leaf_cell_class(row, child), want, "{child}");
            }
        }
        assert!(cells >= 22, "the shipped leaves that are cells: {cells}");
        // Outside a row a column says nothing, and a container brings its own class.
        let leaf = json!({"type": "text", "col": 3});
        assert_eq!(leaf_cell_class(&json!({"type": "row"}), &leaf).as_deref(), Some("col-3"));
        assert_eq!(leaf_cell_class(&json!({"type": "container", "layout": "row"}), &leaf), None);
        assert_eq!(leaf_cell_class(&json!({"type": "row"}), &json!({"type": "container", "col": 9})), None);
        assert_eq!(leaf_cell_class(&json!({"type": "row"}), &json!({"type": "text"})), None);
    }

    #[test]
    fn a_cell_that_is_a_row_lays_its_children_in_a_row() {
        let cells = shipped(&|v| v["type"] == "container" && v["layout"] == "row" && v["col"].is_u64());
        assert!(cells.len() >= 12, "the shipped cells that are rows: {}", cells.len());
        for c in &cells {
            assert_eq!(container_flow(c), "display:flex;flex-direction:row;", "{c}");
        }
        // The controls: a plain cell and a 12-column row that is a cell keep Bootstrap's flow, and
        // a container outside a row is a column unless it says otherwise.
        assert_eq!(container_flow(&json!({"type": "container", "col": 9})), "");
        assert_eq!(container_flow(&json!({"type": "container", "col": 9, "layout": "column"})), "");
        assert_eq!(container_flow(&json!({"type": "row", "col": 9})), "");
        assert_eq!(container_flow(&json!({"type": "container"})), "display:flex;flex-direction:column;");
        assert_eq!(container_flow(&json!({"type": "container", "layout": "row"})), "display:flex;flex-direction:row;");
        assert_eq!(container_flow(&json!({"type": "row"})), "display:flex;flex-direction:row;");
    }
}

/// Row 66 (b): a Path B body beside a classic dock scrollbar. Measured on main
/// a0f939ea with 16-px bars: the dock's client box is 222 and the body 228, so
/// the dock scrolled sideways by 6 px on any classic-scrollbar platform.
#[cfg(test)]
mod path_b_scrollbar_tests {
    use super::{path_b_avail_w, PATH_B_DOCK_W};

    #[test]
    fn with_no_scrollbar_the_width_is_the_canonical_228() {
        assert_eq!(path_b_avail_w(0), PATH_B_DOCK_W);
        assert_eq!(PATH_B_DOCK_W, 228);
    }

    #[test]
    fn a_classic_scrollbar_takes_its_width_from_the_body() {
        assert_eq!(path_b_avail_w(16), 212);
        assert_eq!(path_b_avail_w(11), 217);
    }
}

/// Row 193: a length input never draws wider than its box. Measured on the PR
/// bundle of #1023 with every dock tab shown: the Properties panel's X, Y, W
/// and H inputs drew 131 px in 79-90-px Path B cells, each cell's
/// `overflow:hidden` cutting the right edge. Their `flex:1` cannot apply in a
/// block-level cell, so the input kept its intrinsic width.
#[cfg(test)]
mod length_input_fits_tests {
    use super::length_input_style;

    #[test]
    fn a_length_input_never_draws_wider_than_its_box() {
        let s = length_input_style("flex:1;");
        let has = |k: &str, v: &str| s.split(';').filter_map(|d| d.split_once(':')).any(|(a, b)| a.trim() == k && b.trim() == v);
        assert!(has("max-width", "100%") && has("box-sizing", "border-box"), "{s}");
        assert!(s.ends_with("flex:1;"), "the declared style still comes last: {s}");
    }
}

/// THE BARE-VERB LAW on the WEB's route (STATUS-jas row 378): every bare verb
/// the schema declares does what its one-key form does, through the same
/// `run_yaml_effects_named` every web action runs (`dispatch_action_in_body`).
/// Row 376's defect was HERE: the bare branch of `run_yaml_effect` returned
/// having done nothing for every verb it did not name, while the one-key arms
/// below it worked. The cases are `test_fixtures/bare_verbs/bare_verbs.json`
/// (`interpreter::bare_verb_corpus`), the verbs the schema's.
#[cfg(test)]
mod bare_verb_law_tests {
    use super::*;
    use crate::document::model::Model;
    use crate::interpreter::bare_verb_corpus as corpus;
    use crate::workspace::app_state::{AppState, TabState};
    use crate::workspace::clipboard::LAST_CLIPBOARD_WRITE;
    use serde_json::{json, Value};

    const PORT: &str = "web";

    /// Everything a bare verb can touch on the web: the active tab's document
    /// (its selection included) and journal, the tab list, what the batch
    /// handed back for the caller to apply (a dialog's open or close: the web's
    /// dialog is a signal outside `AppState`), the clipboard write, and the
    /// queued host writes.
    fn fingerprint(st: &AppState, deferred: &[Value], clipboard: Option<String>) -> Value {
        let tab = st.tab().expect("the case's tab");
        json!({
            "document": corpus::document_json(tab.model.document()),
            "journal_head": tab.model.journal_head(),
            "can_undo": tab.model.can_undo(),
            "is_modified": tab.model.is_modified(),
            "in_txn": tab.model.in_txn(),
            "tabs": st.tabs.len(),
            "active_tab": st.active_tab,
            "deferred": deferred,
            "clipboard_write": clipboard,
            "pending_writes": st.pending_writes.len(),
        })
    }

    fn run(st: &mut AppState, effects: &[Value]) -> Vec<Value> {
        let ctx = build_appstate_ctx(&serde_json::Map::new(), st);
        run_yaml_effects_named(effects, &ctx, st, None)
    }

    /// (nothing, one-key, bare) for one case: three fresh apps holding one tab
    /// on ONE decode of the setup file (the host's saved version beside it),
    /// the setup run as its own batch, then the subject batch.
    fn outcomes(case: &Value) -> [Value; 3] {
        let doc = crate::geometry::svg::open_svg_document(&corpus::svg(case["setup_svg"].as_str().unwrap()));
        let saved = case.get("host_saved_svg").and_then(Value::as_str).map(corpus::svg);
        corpus::subjects(case).map(|subject| {
            let mut st = AppState::new();
            st.tabs.clear();
            st.tabs.push(TabState::with_model_and_saved(Model::new(doc.clone(), None), saved.clone()));
            st.active_tab = 0;
            let setup = corpus::setup(case);
            if !setup.is_empty() {
                let _ = run(&mut st, &setup);
            }
            let _ = LAST_CLIPBOARD_WRITE.with(|l| l.borrow_mut().take());
            let deferred = run(&mut st, &subject);
            let clipboard = LAST_CLIPBOARD_WRITE.with(|l| l.borrow_mut().take());
            fingerprint(&st, &deferred, clipboard)
        })
    }

    #[test]
    fn a_bare_verb_does_what_its_one_key_form_does_on_the_web() {
        corpus::assert_all(PORT, &corpus::checked_cases(), outcomes);
    }
}

/// THE WEB NAMES AN EFFECT IT DOES NOT RUN (STATUS-jas row 381). Until row 381
/// `run_yaml_effect` fell off its last arm and returned having done nothing,
/// with no word, for any key it had no arm for, and the `doc.*` hand-off to the
/// shared runner dropped that runner's report. Now both name the key: the
/// reference's `{level: warning, key, reason: unknown_effect}` (a console
/// warning in the app; [`take_unknown_effects`] here). The census drives the
/// shipped population, `test_fixtures/unknown_effect/shipped_verbs.json`, and
/// requires what the web names unknown to equal the fixture's `web` row.
#[cfg(test)]
mod unknown_effect_tests {
    use super::*;
    use crate::workspace::app_state::{AppState, TabState};
    use serde_json::{json, Value};

    const PORT: &str = "web";

    /// `test_fixtures/<rel>`, parsed. The corpus-completeness gate reads a
    /// `read_fixture("<family>/<file>")` call as this runner's claim on the file.
    fn read_fixture(rel: &str) -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../test_fixtures").join(rel);
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()))
    }

    fn fixture() -> Value {
        read_fixture("unknown_effect/shipped_verbs.json")
    }

    /// The keys one batch names unknown, on a fresh app holding one empty tab.
    fn unknown(effects: &[Value]) -> Vec<String> {
        let mut st = AppState::new();
        st.tabs.clear();
        st.tabs.push(TabState::new());
        st.active_tab = 0;
        let _ = take_unknown_effects();
        let ctx = build_appstate_ctx(&serde_json::Map::new(), &st);
        let _ = run_yaml_effects_named(effects, &ctx, &mut st, None);
        take_unknown_effects()
    }

    #[test]
    fn an_effect_the_web_does_not_run_is_named() {
        assert_eq!(unknown(&[json!({"planted_verb": null})]), vec!["planted_verb"]);
    }

    /// A `doc.*` key no arm here takes goes to the shared runner; ITS report
    /// is the web's word for it.
    #[test]
    fn a_doc_effect_the_shared_runner_does_not_run_is_named() {
        assert_eq!(unknown(&[json!({"doc.planted_verb": null})]), vec!["doc.planted_verb"]);
    }

    #[test]
    fn an_effect_the_web_runs_is_not_named() {
        // CONTROLS: an arm here (row 378's), the dialog hand-back (no arm
        // returns, the caller opens it), and one the shared runner takes.
        assert_eq!(unknown(&[json!({"doc.copy_selection_to_clipboard": null})]), Vec::<String>::new());
        assert_eq!(unknown(&[json!({"open_dialog": {"id": "scale"}})]), Vec::<String>::new());
        assert_eq!(unknown(&[json!({"doc.zoom.set": {"level": 2.0}})]), Vec::<String>::new());
    }

    #[test]
    fn the_as_binding_is_not_the_verb() {
        assert_eq!(unknown(&[json!({"planted_verb": null, "as": "x"})]), vec!["planted_verb"]);
    }

    /// The census found the web had no `preferences.toggle_member` (Brushes'
    /// persistent-library toggle): the shared runner's arm, which the web
    /// never reaches (it hands the shared runner `doc.*` keys only).
    #[test]
    fn the_web_toggles_a_list_preference() {
        use crate::interpreter::preferences::current;
        let lib = json!("a_web_library");
        let held = || current()["brushes"]["persistent_libraries"].as_array()
            .expect("a list preference").iter().any(|e| e == &lib || e.get("id") == Some(&lib));
        assert!(!held(), "CONTROL: the bundle does not hold it");
        let toggle = json!({"preferences.toggle_member":
            {"key": "brushes.persistent_libraries", "value": "'a_web_library'"}});
        assert_eq!(unknown(&[toggle.clone()]), Vec::<String>::new());
        assert!(held(), "the toggle adds the member");
        assert_eq!(unknown(&[toggle]), Vec::<String>::new());
        assert!(!held(), "a second toggle removes it");
    }

    /// The web's deliberate silences are NARROW: each names only the shipped
    /// argument it is silent for, and any other is still named.
    #[test]
    fn a_deliberate_no_op_on_the_web_is_narrow() {
        for silent in [
            json!({"increment": {"key": "tab_count", "by": 1}}),
            json!({"decrement": {"key": "tab_count", "by": 1}}),
            json!({"swap_panel_state": {"panel": "stroke", "keys": ["start_arrowhead", "end_arrowhead"]}}),
            json!({"log": "a message"}),
        ] {
            assert_eq!(unknown(&[silent.clone()]), Vec::<String>::new(), "{silent}");
        }
        for (named, key) in [
            (json!({"increment": {"key": "a_planted_count", "by": 1}}), "increment"),
            (json!({"decrement": {"key": "a_planted_count", "by": 1}}), "decrement"),
            (json!({"swap_panel_state": {"panel": "a_planted_panel", "keys": ["a", "b"]}}), "swap_panel_state"),
        ] {
            assert_eq!(unknown(&[named.clone()]), vec![key], "{named}");
        }
    }

    /// The census's first run could not read `geometry.export_pdf`: its arm
    /// reached `web_sys::window()`, which PANICS off wasm (row 376's
    /// `clipboard_write`, the same class). The download is now compiled for
    /// wasm alone and a test reads what the browser was handed.
    #[test]
    fn the_web_exports_a_pdf_as_a_browser_download() {
        use crate::workspace::clipboard::LAST_DOWNLOAD;
        let _ = LAST_DOWNLOAD.with(|l| l.borrow_mut().take());
        assert_eq!(unknown(&[json!({"geometry.export_pdf": {"filename_hint": "art.pdf"}})]), Vec::<String>::new());
        let (name, mime, bytes) = LAST_DOWNLOAD.with(|l| l.borrow_mut().take()).expect("a download");
        assert_eq!((name.as_str(), mime.as_str()), ("art.pdf", "application/pdf"));
        assert!(bytes.starts_with(b"%PDF-"), "a PDF: {:?}", &bytes[..bytes.len().min(8)]);
    }

    #[test]
    fn every_shipped_verb_the_web_does_not_run_is_declared_and_no_declaration_is_stale() {
        let fx = fixture();
        let verbs = fx["verbs"].as_object().expect("verbs");
        assert!(verbs.len() >= 120, "CONTROL: the population is the shipped one: {}", verbs.len());
        let declared: std::collections::BTreeSet<String> = fx["not_run"][PORT].as_object()
            .unwrap_or_else(|| panic!("the fixture has a {PORT} row"))
            .keys().cloned().collect();
        let mut unrun = std::collections::BTreeSet::new();
        // A verb whose arm panics off wasm (a browser API) is named, never
        // read as run or not run.
        let mut panicked = Vec::new();
        for (verb, arg) in verbs {
            let mut one = serde_json::Map::new();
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
        assert!(silent.is_empty(), "shipped verbs the web does not run, undeclared: {silent:?}");
        assert!(stale.is_empty(), "declared not-run, but the web runs them now: drop the rows: {stale:?}");
    }
}

#[cfg(test)]
mod brush_options_confirm_web_tests {
    use super::*;
    use crate::workspace::app_state::{AppState, TabState};
    use serde_json::{json, Map, Value};

    fn fresh_app() -> AppState {
        let mut st = AppState::new();
        st.tabs.clear();
        st.tabs.push(TabState::new());
        st.active_tab = 0;
        st
    }

    fn json_map(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap_or_default()
    }

    fn open_brush_options(
        st: &mut AppState,
        params: Value,
    ) -> Option<super::super::dialog_state::DialogState> {
        let mut dialog = None;
        let deferred = dispatch_action("open_brush_options", &json_map(params), st);
        apply_deferred_dialog_effects_to(&deferred, st, &mut dialog);
        dialog
    }

    fn ok_button_params() -> Map<String, Value> {
        json_map(json!({
            "mode": "param.mode",
            "library": "param.library",
            "brush_slug": "param.brush_slug",
        }))
    }

    fn apply_button_params() -> Map<String, Value> {
        json_map(json!({
            "library": "param.library",
            "brush_slug": "param.brush_slug",
        }))
    }

    #[test]
    fn web_brush_options_create_ok_appends_brush_to_library() {
        let mut st = fresh_app();
        let before_len = st.brush_libraries["default_brushes"]["brushes"]
            .as_array()
            .expect("default_brushes")
            .len();

        let mut dialog = open_brush_options(
            &mut st,
            json!({ "mode": "create", "library": "default_brushes" }),
        );
        {
            let ds = dialog.as_mut().expect("brush_options opened");
            assert_eq!(ds.id, "brush_options");
            ds.set_value("brush_name", json!("Wide Nib"));
            ds.set_value("angle", json!(45.0));
            ds.set_value("roundness", json!(60.0));
            ds.set_value("size", json!(12.0));
        }

        let _ = take_unknown_effects();
        click_dialog_action_button("brush_options_confirm", &ok_button_params(), &mut st, &mut dialog);
        let unknown = take_unknown_effects();

        assert!(unknown.is_empty(), "brush.options_confirm must run, not be reported unknown: {unknown:?}");
        assert!(dialog.is_none(), "Brush Options should close after create OK");
        let brushes = st.brush_libraries["default_brushes"]["brushes"]
            .as_array()
            .expect("brushes array");
        assert_eq!(brushes.len(), before_len + 1, "create OK must append the new brush");
        let added = brushes.last().expect("appended brush");
        assert_eq!(added["name"], "Wide Nib");
        assert_eq!(added["slug"], "wide_nib");
        assert_eq!(added["type"], "calligraphic");
        assert_eq!(added["angle"], 45.0);
        assert_eq!(added["roundness"], 60.0);
        assert_eq!(added["size"], 12.0);
    }

    #[test]
    fn web_brush_options_library_edit_ok_opens_confirm_and_apply_updates_brush() {
        let mut st = fresh_app();
        let before_len = st.brush_libraries["default_brushes"]["brushes"]
            .as_array()
            .expect("default_brushes")
            .len();

        let mut dialog = open_brush_options(
            &mut st,
            json!({
                "mode": "library_edit",
                "library": "default_brushes",
                "brush_slug": "round_3pt",
            }),
        );
        {
            let ds = dialog.as_mut().expect("brush_options opened");
            assert_eq!(ds.id, "brush_options");
            assert_eq!(ds.get_value("brush_name"), json!("3 pt. Round"), "library_edit init loads master name");
            ds.set_value("brush_name", json!("Round Three"));
            ds.set_value("size", json!(9.0));
        }

        // First OK opens apply_to_strokes_confirm nested over Brush Options; library untouched.
        click_dialog_action_button("brush_options_confirm", &ok_button_params(), &mut st, &mut dialog);
        {
            let confirm = dialog.as_ref().expect("apply_to_strokes_confirm opened");
            assert_eq!(confirm.id, "apply_to_strokes_confirm");
            assert_eq!(confirm.params.get("brush_name"), Some(&json!("Round Three")));
            assert_eq!(confirm.params.get("library"), Some(&json!("default_brushes")));
            assert_eq!(confirm.params.get("brush_slug"), Some(&json!("round_3pt")));
            assert_eq!(confirm.parent.as_deref().map(|p| p.id.as_str()), Some("brush_options"));
        }
        assert_eq!(
            st.brush_libraries["default_brushes"]["brushes"][1]["name"],
            json!("3 pt. Round"),
            "library_edit OK must not mutate master brush before Apply"
        );

        // Cancel on the confirm returns to Brush Options with the edit still pending.
        click_dialog_action_button("dismiss_dialog", &Map::new(), &mut st, &mut dialog);
        {
            let back = dialog.as_ref().expect("returned to brush_options");
            assert_eq!(back.id, "brush_options");
            assert_eq!(back.get_value("brush_name"), json!("Round Three"));
            assert_eq!(back.get_value("size"), json!(9.0));
        }
        assert_eq!(st.brush_libraries["default_brushes"]["brushes"][1]["name"], json!("3 pt. Round"));

        // OK again, then Apply commits the edit to the master brush and closes both dialogs.
        click_dialog_action_button("brush_options_confirm", &ok_button_params(), &mut st, &mut dialog);
        assert_eq!(dialog.as_ref().map(|d| d.id.as_str()), Some("apply_to_strokes_confirm"));

        let _ = take_unknown_effects();
        click_dialog_action_button(
            "apply_brush_changes_to_strokes",
            &apply_button_params(),
            &mut st,
            &mut dialog,
        );
        let unknown = take_unknown_effects();

        assert!(unknown.is_empty(), "Apply must run brush.options_confirm without unknown effects: {unknown:?}");
        assert!(dialog.is_none(), "Apply must close both confirm and Brush Options");
        let brushes = st.brush_libraries["default_brushes"]["brushes"]
            .as_array()
            .expect("brushes array");
        assert_eq!(brushes.len(), before_len, "library_edit updates in place");
        assert_eq!(brushes[1]["slug"], "round_3pt");
        assert_eq!(brushes[1]["name"], "Round Three");
        assert_eq!(brushes[1]["size"], 9.0);
    }

    #[test]
    fn web_brush_options_instance_edit_ok_writes_selection_overrides() {
        let mut st = fresh_app();
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" viewBox="0 0 100 100" width="100" height="100"><g inkscape:groupmode="layer" inkscape:label="Layer 1"><path d="M 10 10 L 90 10" fill="none" stroke="rgb(0,0,0)" stroke-width="2"/></g></svg>"#;
        let mut doc = crate::geometry::svg::svg_to_document(svg);
        doc.selection = vec![crate::document::document::ElementSelection::all(vec![0, 0])];
        st.tabs[0].model.set_document_for_test(doc);

        let mut dialog = open_brush_options(
            &mut st,
            json!({
                "mode": "instance_edit",
                "library": "default_brushes",
                "brush_slug": "round_3pt",
            }),
        );
        {
            let ds = dialog.as_mut().expect("brush_options opened");
            assert_eq!(ds.id, "brush_options");
            ds.set_value("angle", json!(30.0));
            ds.set_value("roundness", json!(75.0));
            ds.set_value("size", json!(11.0));
        }

        let _ = take_unknown_effects();
        click_dialog_action_button("brush_options_confirm", &ok_button_params(), &mut st, &mut dialog);
        let unknown = take_unknown_effects();

        assert!(unknown.is_empty(), "instance_edit OK must run brush.options_confirm: {unknown:?}");
        assert!(dialog.is_none(), "Brush Options should close after instance_edit OK");
        assert_eq!(
            st.brush_libraries["default_brushes"]["brushes"][1]["name"],
            json!("3 pt. Round"),
            "instance_edit must leave master brush untouched"
        );
        let elem = st.tabs[0].model.document().get_element(&vec![0, 0]).expect("selected element");
        let overrides_str = match elem {
            crate::geometry::element::Element::Path(p) => p.stroke_brush_overrides.as_deref(),
            _ => None,
        }
        .expect("instance_edit OK must write stroke_brush_overrides on the selection");
        let overrides: Value = serde_json::from_str(overrides_str).expect("valid overrides JSON");
        assert_eq!(overrides["angle"], 30.0);
        assert_eq!(overrides["roundness"], 75.0);
        assert_eq!(overrides["size"], 11.0);
    }

    fn find_widget_by_id<'a>(node: &'a Value, target_id: &str) -> Option<&'a Value> {
        if let Some(obj) = node.as_object() {
            if obj.get("id").and_then(|v| v.as_str()) == Some(target_id) {
                return Some(node);
            }
            for v in obj.values() {
                if let Some(found) = find_widget_by_id(v, target_id) {
                    return Some(found);
                }
            }
        } else if let Some(arr) = node.as_array() {
            for item in arr {
                if let Some(found) = find_widget_by_id(item, target_id) {
                    return Some(found);
                }
            }
        }
        None
    }

    fn dialog_widget(dialog_id: &str, widget_id: &str) -> Value {
        let ws = super::super::workspace::Workspace::load().expect("workspace loads");
        let dlg = ws.dialog(dialog_id).expect("dialog exists");
        find_widget_by_id(&dlg["content"], widget_id)
            .unwrap_or_else(|| panic!("widget {widget_id} not found in dialog {dialog_id}"))
            .clone()
    }

    #[test]
    fn web_brush_options_create_ok_typed_string_size_commits_number() {
        let mut st = fresh_app();
        let before_len = st.brush_libraries["default_brushes"]["brushes"]
            .as_array()
            .expect("default_brushes")
            .len();

        let size_widget = dialog_widget("brush_options", "bo_cal_size_base");
        let angle_widget = dialog_widget("brush_options", "bo_cal_angle_base");
        let roundness_widget = dialog_widget("brush_options", "bo_cal_roundness_base");

        let mut dialog = open_brush_options(
            &mut st,
            json!({ "mode": "create", "library": "default_brushes" }),
        );
        {
            let ds = dialog.as_mut().expect("brush_options opened");
            assert_eq!(ds.id, "brush_options");
            ds.set_value("brush_name", json!("Typed Size Brush"));
            commit_dialog_input(&angle_widget, "angle", "45", ds);
            commit_dialog_input(&roundness_widget, "roundness", "60", ds);
            commit_dialog_input(&size_widget, "size", "20", ds);
        }

        let _ = take_unknown_effects();
        click_dialog_action_button("brush_options_confirm", &ok_button_params(), &mut st, &mut dialog);
        let unknown = take_unknown_effects();

        assert!(unknown.is_empty(), "brush.options_confirm must run, not be reported unknown: {unknown:?}");
        assert!(dialog.is_none(), "Brush Options should close after create OK");
        let brushes = st.brush_libraries["default_brushes"]["brushes"]
            .as_array()
            .expect("brushes array");
        assert_eq!(brushes.len(), before_len + 1, "create OK must append the new brush");
        let added = brushes.last().expect("appended brush");
        assert_eq!(added["size"], 20.0);
        assert_eq!(added["angle"], 45.0);
        assert_eq!(added["roundness"], 60.0);
        assert_eq!(added["name"], "Typed Size Brush");
    }

    #[test]
    fn web_blob_brush_options_combo_box_commits_clamped_numbers() {
        let st = fresh_app();
        let live_state = crate::workspace::dock_panel::build_live_state_map(&st);
        let outer = build_dialog_outer_scope(&st);
        let mut dialog = super::super::dialog_state::build_dialog_state(
            "blob_brush_tool_options",
            &Map::new(),
            &live_state,
            &outer,
        );

        let size_widget = dialog_widget("blob_brush_tool_options", "bbo_size_base");
        let angle_widget = dialog_widget("blob_brush_tool_options", "bbo_angle_base");
        let roundness_widget = dialog_widget("blob_brush_tool_options", "bbo_roundness_base");

        let ds = dialog.as_mut().expect("blob_brush_tool_options opened");
        assert_eq!(ds.id, "blob_brush_tool_options");

        // Typed numeric text parses as JSON number and clamps to declared bounds.
        assert_eq!(commit_dialog_input(&size_widget, "size", "20", ds), Some(json!(20.0)));
        assert_eq!(ds.get_value("size"), json!(20.0));
        // Empty/whitespace text is refused and leaves prior value intact.
        assert_eq!(commit_dialog_input(&size_widget, "size", "   ", ds), None);
        assert_eq!(ds.get_value("size"), json!(20.0));
        // Below min (0.5) clamps to 0.5; above max (500) clamps to 500.
        assert_eq!(commit_dialog_input(&size_widget, "size", "0", ds), Some(json!(0.5)));
        assert_eq!(commit_dialog_input(&size_widget, "size", "9999", ds), Some(json!(500.0)));
        assert_eq!(commit_dialog_input(&angle_widget, "angle", "-999", ds), Some(json!(-180.0)));
        assert_eq!(commit_dialog_input(&roundness_widget, "roundness", "150", ds), Some(json!(100.0)));
        assert_eq!(ds.get_value("size"), json!(500.0));
        assert_eq!(ds.get_value("angle"), json!(-180.0));
        assert_eq!(ds.get_value("roundness"), json!(100.0));
    }

    #[test]
    fn web_dialog_input_siblings_commit_via_parse_commit() {
        let mut st = fresh_app();
        let mut dialog = open_brush_options(
            &mut st,
            json!({ "mode": "create", "library": "default_brushes" }),
        );
        let ds = dialog.as_mut().expect("brush_options opened");

        // combo_box preserves non-numeric text (e.g. "Auto") and clamps numbers.
        let combo = json!({ "type": "combo_box", "min": 0, "max": 100 });
        assert_eq!(commit_dialog_input(&combo, "size", "Auto", ds), Some(json!("Auto")));
        assert_eq!(ds.get_value("size"), json!("Auto"));
        assert_eq!(commit_dialog_input(&combo, "size", "250", ds), Some(json!(100.0)));
        assert_eq!(ds.get_value("size"), json!(100.0));

        // select, icon_select, and icon_button_group return the matching option's declared value.
        for kind in ["select", "icon_select", "icon_button_group"] {
            let widget = json!({
                "type": kind,
                "options": [
                    { "label": "Small", "value": 12 },
                    "separator",
                    { "label": "Large", "value": 24 },
                ]
            });
            assert_eq!(commit_dialog_input(&widget, "size", "24", ds), Some(json!(24)), "{kind}");
            assert_eq!(ds.get_value("size"), json!(24), "{kind}");
            // Unknown or divider value is refused, leaving state untouched.
            assert_eq!(commit_dialog_input(&widget, "size", "separator", ds), None, "{kind}");
            assert_eq!(ds.get_value("size"), json!(24), "{kind}");
        }

        // slider parses, snaps to step, clamps, and refuses non-numeric input.
        let slider = json!({ "type": "slider", "min": 1, "max": 5, "step": 1 });
        assert_eq!(commit_dialog_input(&slider, "size", "3.6", ds), Some(json!(4.0)));
        assert_eq!(ds.get_value("size"), json!(4.0));
        assert_eq!(commit_dialog_input(&slider, "size", "not-a-number", ds), None);
        assert_eq!(ds.get_value("size"), json!(4.0));
    }

    #[test]
    fn dialog_input_renderers_commit_through_one_host() {
        let src = include_str!("renderer.rs");
        let body = |name: &str| -> &str {
            let head = format!("\nfn {name}(");
            assert_eq!(src.matches(&head).count(), 1, "fn {name} in renderer.rs");
            let start = src.find(&head).unwrap() + 1;
            let len = src[start..].find("\n}\n").expect("a closing brace in column 0");
            &src[start..start + len]
        };
        for name in [
            "render_combo_box",
            "render_select",
            "render_icon_select",
            "render_icon_button_group",
            "render_slider",
        ] {
            assert_eq!(
                body(name).matches("commit_dialog_input(").count(),
                1,
                "{name} must commit dialog values through commit_dialog_input"
            );
        }
    }
}

#[cfg(test)]
mod batch_action_name_web_tests {
    use super::run_yaml_effects_named;
    use serde_json::json;

    #[test]
    fn batch_action_name_restores_on_original_tab_when_batch_switches_or_removes_tabs() {
        let mut st = crate::workspace::app_state::AppState::new();
        while st.tabs.len() < 2 {
            st.tabs.push(crate::workspace::app_state::TabState::new());
        }
        st.active_tab = 1;
        // An action batch running on tab 1 dispatches `remove_tab` on tab 0,
        // shifting the original tab 1 to index 0. Its `batch_action_name` must
        // still be restored on that original tab's model.
        let effects = [json!({
            "dispatch": {
                "action": "remove_tab",
                "params": { "index": "0" }
            }
        })];
        let _ = run_yaml_effects_named(&effects, &json!({}), &mut st, Some("close_other_tab"));
        assert_eq!(st.tabs.len(), 1);
        assert_eq!(
            st.tabs[0].model.batch_action_name, None,
            "batch_action_name must be restored on the original tab even when indices shift"
        );
        // Standalone edit afterwards remains anonymous.
        st.tabs[0].model.edit_document(crate::document::document::Document::default());
        assert!(
            st.tabs[0].model.journal().iter().all(|t| t.name.is_none()),
            "no leaked action name after tab-shifting batch"
        );
    }
}
