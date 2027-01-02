//! Main Dioxus application component.
//!
//! Hosts the toolbar, tab bar, canvas, and wires keyboard shortcuts.
//! State types live in `app_state`, clipboard/file I/O in `clipboard`,
//! and keyboard handlers in `keyboard`.

use std::cell::RefCell;
use std::rc::Rc;

use dioxus::prelude::*;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;

use crate::document::controller::{
    FillSummary, StrokeSummary,
    selection_stroke_summary,
};
use crate::geometry::element::{Color, Stroke};
use super::app_state::{Act, AppState};
use super::keyboard::{make_keydown_handler, make_keyup_handler, APP_ROOT_ID};
use super::theme::*;
// ColorPickerDialogView removed — color picker now uses YAML dialog system
use super::menu_bar::MenuBarView;
// SaveAsDialogView removed — workspace save-as now uses YAML dialog system
use super::dock_panel::{DragState, DockGroupsView, FloatingDocksView};
use crate::panels::panel_menu_state::{PanelMenuState, MenuBarState};
use crate::panels::panel_menu_view::PanelMenuOverlay;

/// The app's own name (`app.yaml`, `app.name`): the accessible name of its root.
fn app_name() -> Option<String> {
    let ws = crate::interpreter::workspace::Workspace::load()?;
    ws.data()["app"]["name"].as_str().map(String::from)
}

/// Build the JS appearance bootstrap from `workspace.json`'s theme and
/// appearances via the single canonical `resolved_theme_colors` function —
/// replacing the former hand-copied 3-table JS literal (Item 41).
/// Defines `JAS_BASE_THEME`, `JAS_ALL_APPEARANCES`, `JAS_APPEARANCES`,
/// `activeAppearanceName`, and the helpers `getAppearanceList`,
/// `getActiveAppearance`, `applyAppearance`, `getAllAppearances`.
pub(crate) fn appearance_bootstrap_js(ws: &crate::interpreter::workspace::Workspace) -> String {
    let theme = ws.theme();
    let base_colors = crate::interpreter::workspace::resolved_theme_colors(theme, Some("dark_gray"));
    let default_active = theme.get("active").and_then(|v| v.as_str()).unwrap_or("dark_gray");
    let mut keys: Vec<String> = theme
        .get("appearances")
        .and_then(|v| v.as_object())
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    keys.sort_by_key(|k| match k.as_str() {
        "dark_gray" => (0, k.clone()),
        "medium_gray" => (1, k.clone()),
        "light_gray" => (2, k.clone()),
        _ => (3, k.clone()),
    });
    let mut all_apps = serde_json::Map::new();
    let mut app_list = Vec::new();
    for name in &keys {
        let label = theme
            .get("appearances")
            .and_then(|a| a.get(name))
            .and_then(|a| a.get("label"))
            .and_then(|v| v.as_str())
            .unwrap_or(name);
        let resolved = crate::interpreter::workspace::resolved_theme_colors(theme, Some(name));
        all_apps.insert(
            name.clone(),
            serde_json::json!({ "label": label, "colors": resolved }),
        );
        app_list.push(serde_json::json!({ "name": name, "label": label }));
    }
    let base_json = serde_json::json!({ "colors": base_colors });
    let all_json = serde_json::Value::Object(all_apps);
    let list_json = serde_json::Value::Array(app_list);
    let active_json = serde_json::Value::String(default_active.to_string());
    format!(
        r##"
(function() {{
    window.JAS_BASE_THEME = {base_json};
    window.JAS_ALL_APPEARANCES = {all_json};
    window.JAS_APPEARANCES = {list_json};
    window.activeAppearanceName = window.activeAppearanceName || {active_json};
    window.applyAppearance = function(name) {{
        var overrides = window.JAS_ALL_APPEARANCES[name];
        if (!overrides) {{
            var userApps = JSON.parse(localStorage.getItem("jas_appearances") || "{{}}");
            overrides = userApps[name] || {{}};
        }}
        var resolved = Object.assign({{}}, window.JAS_BASE_THEME.colors, overrides.colors || {{}});
        var root = document.documentElement;
        for (var k in resolved) {{
            if (resolved.hasOwnProperty(k)) {{
                root.style.setProperty("--jas-" + k.replace(/_/g, "-"), resolved[k]);
            }}
        }}
        window.activeAppearanceName = name;
    }};
    window.getActiveAppearance = function() {{ return window.activeAppearanceName; }};
    window.getAppearanceList = function() {{ return JSON.stringify(window.JAS_APPEARANCES); }};
    window.getAllAppearances = function() {{ return JSON.stringify(window.JAS_ALL_APPEARANCES); }};
    window.applyAppearance(window.activeAppearanceName);
    console.log("[jas] appearance bootstrap loaded:", window.JAS_APPEARANCES.length, "appearances");
}})();
"##
    )
}

/// A key pressed while nothing has the focus is the app's. When the focused
/// element goes away (a dialog's button, as it closes the dialog) the browser
/// leaves the focus on the page's body, outside the root that owns the key
/// handlers, and every shortcut was dead until the canvas was clicked. The
/// key gives the root the focus and is sent on to it, so this holds however
/// the focus was lost. A key with a focused field is never touched.
pub(crate) const KEYBOARD_HOME_JS: &str = r##"
(function () {
  if (window.__jasKeyboardHome) return;
  window.__jasKeyboardHome = true;
  function home(e) {
    if (e.target !== document.body && e.target !== document.documentElement) return;
    var root = document.getElementById('jas-app-root');
    if (!root) return;
    root.focus({ preventScroll: true });
    e.stopImmediatePropagation();
    if (!root.dispatchEvent(new KeyboardEvent(e.type, e))) e.preventDefault();
  }
  document.addEventListener('keydown', home, true);
  document.addEventListener('keyup', home, true);
})();
"##;

/// JS installed at App mount to track the user's input MODALITY — mouse vs
/// keyboard — as a `data-input-modality` attribute on the document root. The
/// focus ring (`.jas-focusable:focus`, App style block) is gated on
/// `:root[data-input-modality="keyboard"]`, so it shows ONLY during keyboard
/// navigation and never on a plain mouse click (CHAINPOLISH). Before this,
/// plain `:focus` painted the accent ring on every mouse click too, so a
/// click read as the CHECKED state.
///
/// Why capture-phase document listeners (rather than CSS `:focus-visible` or
/// a Dioxus signal on the root div): the ring must be correct SYNCHRONOUSLY,
/// the instant `:focus` lands. A capture-phase listener runs top-down BEFORE
/// the target element receives focus, so the modality attribute is already
/// right when `:focus` matches — no one-frame flash. `:focus-visible` was
/// tried and rejected (several panels nest the button inside containers that
/// strip focus before the browser's heuristic registers keyboard modality);
/// a signal-driven attribute on the root div updates a render LATER than the
/// synchronous focus move, which would flash the ring on mouse clicks (the
/// reported bug).
///
/// Rule: a `pointerdown` (mouse / pen / touch) sets "mouse"; a `keydown` of
/// any NON-modifier key sets "keyboard" — a bare Shift/Ctrl/Alt/Meta held for
/// a mouse-driven shortcut must NOT flip the modality to keyboard, or the ring
/// would reappear mid-drag. Idempotent: a window flag guards a re-mount from
/// double-installing the listeners.
pub(crate) const INPUT_MODALITY_JS: &str = r##"
(function() {
    if (window.__jasInputModalityInstalled) return;
    window.__jasInputModalityInstalled = true;
    var root = document.documentElement;
    var MODIFIERS = { Control:1, Shift:1, Alt:1, Meta:1, CapsLock:1,
                      NumLock:1, ScrollLock:1, Fn:1, Hyper:1, Super:1 };
    document.addEventListener('pointerdown', function() {
        root.setAttribute('data-input-modality', 'mouse');
    }, true);
    document.addEventListener('keydown', function(e) {
        if (!MODIFIERS[e.key]) {
            root.setAttribute('data-input-modality', 'keyboard');
        }
    }, true);
})();
"##;

/// Self-hosted Bootstrap 5.3.3 (full file, verbatim; MIT banner retained).
/// Embedded at compile time so the deployed demo makes no third-party
/// requests. Installed by `install_vendor_stylesheet` below.
const VENDOR_BOOTSTRAP_CSS: &str =
    include_str!("../../assets/vendor/bootstrap-5.3.3.min.css");

/// Put `VENDOR_BOOTSTRAP_CSS` into `<head>` exactly once per boot.
///
/// This used to be `document::Style { {include_str!(...)} }` in the App's
/// rsx, which logged this warning:
///
///   Changing the props of `Style {}` is not supported
///
/// The warning was NOT about theme values (the theme has flowed through
/// `:root` custom properties since the appearance work — this stylesheet is
/// a compile-time constant and never changed). It came from
/// `dioxus_document::use_update_warning`
/// (dioxus-document-0.7.9 `src/elements/mod.rs:25`, called from
/// `style.rs:78`), which compares the whole `StyleProps` against the props
/// captured at mount and `tracing::warn!`s on every render they differ —
/// it is not latched. `StyleProps` carries `children: Element`, and
/// `VNode`'s `PartialEq` is `Rc::ptr_eq` (dioxus-core-0.7.9
/// `src/nodes.rs:109`) — a fresh Rc every time the parent renders. So a
/// `document::Style` with INLINE children can never compare equal on a
/// re-render, and the warning fires once per App render for as long as the
/// component is mounted — not once per boot — no matter what the CSS says.
/// Head components are insert-once by contract; passing one a 200 KB child
/// that is rebuilt (and re-allocated) on every App render was the wrong
/// shape for the job.
///
/// So install it directly, in the same once-at-mount `use_hook` idiom the
/// appearance/input-modality bootstraps use. Inserted as the FIRST child of
/// `<head>`, which keeps the cascade order `document::Style` gave us: vendor
/// CSS in the head, the app's own inline `style` block later in the body, so
/// the app's rules still win ties. Idempotent via an id, so a re-mount can
/// never double-install it.
#[cfg(target_arch = "wasm32")]
fn install_vendor_stylesheet() {
    const ID: &str = "jas-vendor-css";
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
    if doc.get_element_by_id(ID).is_some() {
        return;
    }
    // query_selector rather than Document::head() so no extra web-sys
    // feature is needed for one call.
    let Ok(Some(head)) = doc.query_selector("head") else { return };
    let Ok(el) = doc.create_element("style") else { return };
    let _ = el.set_attribute("id", ID);
    el.set_text_content(Some(VENDOR_BOOTSTRAP_CSS));
    let first = head.first_child();
    let _ = head.insert_before(&el, first.as_ref());
}

/// Translate a yaml-declared cursor name into a value the browser recognizes
/// as a CSS `cursor` keyword. Shared with `tools::yaml_tool` so both the web
/// app and the non-web engine tests pin the same table against
/// `test_fixtures/cursor_states/cursor_states.json`.
use crate::tools::yaml_tool::yaml_cursor_to_css;

use crate::tools::tool::OpenedDialog;

/// Give the active tool a double click at (`x`, `y`) of the canvas; the dialog
/// it opened, if any (the Artboard tool's options).
fn double_click_tool(st: &mut AppState, x: f64, y: f64) -> OpenedDialog {
    let kind = st.active_tool;
    let app_state = crate::workspace::dock_panel::build_tool_state_map(st);
    let facts = st.artboard_tool_facts();
    let tab = st.tab_mut()?;
    let tool = tab.tools.get_mut(&kind)?;
    tool.sync_global_state(&app_state);
    tool.set_document_facts(&facts);
    tool.on_double_click(&mut tab.model, x, y);
    let (pending, opened) = (tool.drain_pending_panel_writes(), tool.take_opened_dialog());
    apply_pending_panel_writes(st, pending);
    opened
}

/// Open in the app's dialog signal what a tool's event opened.
fn open_tool_dialog(st: &AppState, opened: OpenedDialog, dialog: &mut Signal<Option<crate::interpreter::dialog_state::DialogState>>) {
    let Some((id, params)) = opened else { return };
    let live_state = crate::workspace::dock_panel::build_live_state_map(st);
    let outer = crate::interpreter::renderer::build_dialog_outer_scope(st);
    crate::interpreter::dialog_view::open_dialog_with_outer(dialog, &id, &params, &live_state, &outer);
}

/// The canvas's CSS cursor, as the tool in use has it now.
fn canvas_cursor_css(st: &AppState) -> String {
    let raw = st.tab()
        .and_then(|tab| tab.tools.get(&st.active_tool).and_then(|t| t.cursor_css_override()))
        .unwrap_or_else(|| st.active_tool.cursor_css().to_string());
    yaml_cursor_to_css(&raw).to_string()
}

/// Put it on the canvas, if that shows another one. A render writes the style
/// too, so the style itself is asked, as the browser gave it back last time.
fn show_canvas_cursor(css: &str) {
    use wasm_bindgen::JsCast;
    thread_local! {
        static SHOWN: RefCell<(String, String)> = const { RefCell::new((String::new(), String::new())) };
    }
    let canvas = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("jas-canvas"))
        .and_then(|c| c.dyn_into::<web_sys::HtmlElement>().ok());
    let Some(canvas) = canvas else { return };
    let now = || canvas.style().get_property_value("cursor").unwrap_or_default();
    if SHOWN.with(|s| *s.borrow() == (css.to_string(), now())) {
        return;
    }
    let _ = canvas.style().set_property("cursor", css);
    SHOWN.with(|s| *s.borrow_mut() = (css.to_string(), now()));
}

/// One move of the pointer, handed to the tool in use.
pub(crate) fn move_in_tool(st: &mut AppState, x: f64, y: f64, shift: bool, alt: bool, free: bool, dragging: bool) {
    say_snapping(st, free);
    let kind = st.active_tool;
    let app_state = crate::workspace::dock_panel::build_tool_state_map(st);
    let facts = st.artboard_tool_facts();
    let pending = if let Some(tab) = st.tab_mut()
        && let Some(tool) = tab.tools.get_mut(&kind) {
            crate::recorder::hooks::pointer_event(
                "move", x, y, shift, alt, dragging, kind, &app_state, &tab.model,
            );
            tool.sync_global_state(&app_state);
            tool.set_document_facts(&facts);
            tool.on_move(&mut tab.model, x, y, shift, alt, dragging);
            tool.drain_pending_panel_writes()
        } else {
            Vec::new()
        };
    apply_pending_panel_writes(st, pending);
}

/// How things catch at this moment (`specification/SNAPPING.md`). `free`: Cmd or
/// Ctrl is held. While a recording runs nothing catches, for a recorded gesture
/// holds the places of the hand alone.
fn how_it_catches(st: &AppState, free: bool) -> Option<crate::document::snap::Snapping> {
    let recording = !crate::recorder::hooks::status().is_empty();
    crate::document::snap::Snapping::now(free || recording, st.align_panel.use_preview_bounds)
}

/// Said before each event of the pointer that the tool gets.
fn say_snapping(st: &mut AppState, free: bool) {
    let now = how_it_catches(st, free);
    if let Some(tab) = st.tab_mut() {
        tab.model.snapping = now;
    }
}

/// Shift, Alt, Cmd or Ctrl went down or up. Where the tool asks for it, its last move is
/// run again with the keys as they are now, so that a line snaps to its step
/// when Shift goes down and not when the hand next trembles.
pub(crate) fn modifiers_in_tool(st: &mut AppState, shift: bool, alt: bool, free: bool) {
    let kind = st.active_tool;
    let snapping = how_it_catches(st, free);
    let again = st.tab().and_then(|tab| tab.tools.get(&kind)).and_then(|tool| tool.move_to_repeat(shift, alt, snapping));
    if let Some((x, y, dragging)) = again {
        move_in_tool(st, x, y, shift, alt, free, dragging);
    }
}

/// Drain a tool's pending panel-state writes and apply each to
/// AppState. Routes by panel id to the matching apply_*_panel_field
/// function. Currently the only panel that canvas tools write to is
/// the artboards panel (per ARTBOARD_TOOL.md §Selection coupling);
/// add new panel routes here when other tools start queuing writes.
fn apply_pending_panel_writes(
    st: &mut AppState,
    pending: Vec<(String, String, serde_json::Value)>,
) {
    use crate::interpreter::renderer::apply_artboards_panel_field;
    for (panel_id, key, value) in pending {
        if panel_id == "artboards" {
            apply_artboards_panel_field(st, &key, &value);
        }
    }
}

/// Toolbar content rendered from YAML. Takes revision as prop so it only
/// re-renders on state changes, not during layout drag/resize.

/// The DOM id of the pane area under the menubar (row 116).
const PANE_AREA_ID: &str = "jas-pane-area";

/// The size the panes are laid out in: the pane area's client size (the
/// window less the menubar), or the window's before the area exists (the
/// first render). Measured 11-12 on main `c22a0e65` at 1600x900: the area was
/// 874 px and every pane, sized to the window, was 900.
#[cfg(target_arch = "wasm32")]
fn pane_area_size(win: &web_sys::Window) -> (f64, f64) {
    if let Some(el) = win.document().and_then(|d| d.get_element_by_id(PANE_AREA_ID)) {
        let (w, h) = (el.client_width() as f64, el.client_height() as f64);
        if w > 0.0 && h > 0.0 {
            return (w, h);
        }
    }
    let vw = win.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(1000.0);
    let vh = win.inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(700.0);
    (vw, vh)
}

/// The pane area's top-left in window coordinates (row 118): the offset that
/// turns a pointer's page position into the pane area's frame, where floating
/// docks are placed and drawn (WORKSPACE.md "Floating dock positions").
/// `(0, 0)` before the area exists, which is the window's own frame.
#[cfg(target_arch = "wasm32")]
fn pane_area_origin(win: &web_sys::Window) -> (f64, f64) {
    win.document()
        .and_then(|d| d.get_element_by_id(PANE_AREA_ID))
        .map(|el| {
            let r = el.get_bounding_client_rect();
            (r.left(), r.top())
        })
        .unwrap_or((0.0, 0.0))
}

#[component]
fn YamlToolbarContent(revision: u64) -> Element {
    use std::sync::OnceLock;
    static TOOLBAR_CONTENT: OnceLock<Option<serde_json::Value>> = OnceLock::new();
    let content = TOOLBAR_CONTENT.get_or_init(|| {
        let ws = crate::interpreter::workspace::Workspace::load()?;
        let layout = ws.data().get("layout")?;
        let toolbar_pane = layout.get("children")?.as_array()?.iter()
            .find(|c| c.get("id").and_then(|i| i.as_str()) == Some("toolbar_pane"))?;
        toolbar_pane.get("content").cloned()
    });
    if let Some(el) = content {
        let app = use_context::<super::app_state::AppHandle>();
        let st = app.borrow();
        let live_state = crate::workspace::dock_panel::build_live_state_map(&st);
        let appearance = st.workspace_layout.appearance.clone();
        drop(st);
        let ws = crate::interpreter::workspace::Workspace::load();
        let icons = ws.as_ref().map(|w| w.icons().clone()).unwrap_or(serde_json::Value::Null);
        let theme_colors = ws
            .as_ref()
            .map(|w| w.theme_colors(Some(&appearance)))
            .unwrap_or(serde_json::Value::Null);
        let eval_ctx = serde_json::json!({
            "state": serde_json::Value::Object(live_state),
            "icons": icons,
            "theme": { "colors": theme_colors },
        });
        crate::interpreter::renderer::render_element(el, &eval_ctx.into())
    } else {
        rsx! { div { "Toolbar not found" } }
    }
}

/// The system asks for less motion: then a step of the view does not glide.
#[cfg(target_arch = "wasm32")]
fn wants_less_motion() -> bool {
    web_sys::window()
        .and_then(|w| w.match_media("(prefers-reduced-motion: reduce)").ok().flatten())
        .is_some_and(|m| m.matches())
}

#[component]
pub fn App() -> Element {
    // Bootstrap the appearance JS that the index.html shipped, which
    // dx ignores — see project_dioxus_assets memory note. Without this
    // the Appearance menu is empty (getAppearanceList is undefined)
    // and applyAppearance / getActiveAppearance are no-ops. Runs once
    // at App mount, before any child components render.
    use_hook(|| {
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(ws) = crate::interpreter::workspace::Workspace::load() {
                let js = appearance_bootstrap_js(&ws);
                let _ = js_sys::eval(&js);
            }
        }
    });

    // Input-modality tracking (CHAINPOLISH): stamp `data-input-modality` on
    // the document root so the `.jas-focusable:focus` ring shows for keyboard
    // navigation only, never on a plain mouse click. Capture-phase document
    // listeners; see INPUT_MODALITY_JS. Runs once at mount, alongside the
    // appearance bootstrap above.
    use_hook(|| {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = js_sys::eval(INPUT_MODALITY_JS);
            let _ = js_sys::eval(KEYBOARD_HOME_JS);
        }
    });

    // Vendored Bootstrap into <head>, once, imperatively — see
    // `install_vendor_stylesheet` for why this is not a `document::Style`.
    use_hook(|| {
        #[cfg(target_arch = "wasm32")]
        {
            install_vendor_stylesheet();
        }
    });

    // The page takes the saved layout's appearance as soon as there is one, as
    // the panels do (`show_appearance`): the bootstrap above knows only the
    // workspace's own.
    let app = use_hook(|| {
        let state = AppState::new();
        state.show_appearance();
        Rc::new(RefCell::new(state))
    });

    // Recorder activation surface (Arc 1 S2): install the
    // window.jas_record_* API and honor ?record=<seam>:<family>.
    // Dormant unless armed; see RECORDER.md.
    {
        let app_rec = app.clone();
        use_hook(move || {
            #[cfg(target_arch = "wasm32")]
            {
                crate::recorder::hooks::install(app_rec.clone());
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let _ = &app_rec;
            }
        });
    }

    let mut revision = use_signal(|| 0u64);
    // The level-2 test hook: window.__jasTest, installed only when the
    // page's query carries ?jas_test=1 (see test_hook.rs). Absent otherwise.
    {
        let app_test = app.clone();
        use_hook(move || {
            #[cfg(target_arch = "wasm32")]
            {
                crate::workspace::test_hook::install(app_test.clone(), revision);
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let _ = &app_test;
            }
        });
    }
    let mut layout_revision = use_signal(|| 0u64);
    // Drag-frame signal — bumped by tool mousemove handlers that only
    // need a canvas repaint (overlay update). Avoids re-rendering the
    // toolbar / dock / menu VDOM on every mousemove during a drag,
    // which the global `revision` signal would otherwise trigger via
    // every component that subscribes to it. The repaint use_effect
    // below subscribes to this signal too, so canvas paint still
    // fires.
    let mut canvas_revision = use_signal(|| 0u64);
    #[cfg(target_arch = "wasm32")]
    let glide_frame_asked = use_hook(|| Rc::new(std::cell::Cell::new(false)));

    // The YAML dialog signal: the canvas, the keyboard handler and the effect
    // below open dialogs in it. The context provider is registered further
    // down, alongside the other menu-bar signals.
    let mut yaml_dialog = use_signal(|| Option::<crate::interpreter::dialog_view::DialogState>::None);

    // Repaint after each render. Also push the canvas widget's
    // current pixel dimensions into the active tab's Model so
    // doc.zoom.fit_* effects can compute fit-to-viewport math.
    {
        let app = app.clone();
        use_effect(move || {
            // Subscribe to both signals so the canvas repaints on
            // canvas-only events (drag-frame mousemoves) AND on
            // every global state change.
            let _rev = revision();
            let _crev = canvas_revision();
            if let Ok(mut st) = app.try_borrow_mut() {
                st.sync_viewport_dimensions();
                // What a tool opened by the change, or as it was left: here and
                // not in `act`, for the toolbar and the menus have ways of their own.
                let said = st.take_tool_dialog();
                open_tool_dialog(&st, said, &mut yaml_dialog);
            }
            if let Ok(st) = app.try_borrow() {
                st.repaint();
                // A move of the pointer repaints the canvas and renders nothing
                // else, and what it is over may ask for another cursor.
                show_canvas_cursor(&canvas_cursor_css(&st));
            }
            // A step of the view that glides: each frame asks for the next.
            // One frame is asked for at a time, and a tab that is not shown
            // is at its end.
            #[cfg(target_arch = "wasm32")]
            {
                let gliding = app.try_borrow_mut().is_ok_and(|mut st| {
                    let still = wants_less_motion();
                    let shown = st.active_tab;
                    for (i, tab) in st.tabs.iter_mut().enumerate() {
                        if i != shown { tab.model.finish_glide(); }
                    }
                    st.tab_mut().is_some_and(|tab| {
                        tab.model.may_glide = !still;
                        tab.model.is_gliding()
                    })
                });
                if gliding && !glide_frame_asked.replace(true) {
                    let app = app.clone();
                    let asked = glide_frame_asked.clone();
                    let (mut rev, mut crev) = (revision, canvas_revision);
                    let frame = wasm_bindgen::closure::Closure::once_into_js(move |now: f64| {
                        asked.set(false);
                        let more = app.try_borrow_mut().map(|mut st| {
                            st.tab_mut().is_some_and(|tab| tab.model.step_glide(now))
                        });
                        // The panels hear of the view when it has come to rest.
                        if more.unwrap_or(true) { crev += 1; } else { rev += 1; }
                    });
                    if let Some(w) = web_sys::window() {
                        let _ = w.request_animation_frame(wasm_bindgen::JsCast::unchecked_ref(&frame));
                    }
                }
            }
        });
    }

    // Blink timer: while a tool is in a text-editing session, bump the
    // revision every ~265ms so the caret blinks. The interval is installed
    // for the lifetime of the component; it cheaply checks each tick whether
    // editing is still active and only triggers a repaint then.
    {
        let app_b = app.clone();
        let mut rev_b = revision;
        use_hook(move || {
            #[cfg(target_arch = "wasm32")]
            {
                use wasm_bindgen::closure::Closure;
                let app_b = app_b.clone();
                let cb = Closure::<dyn FnMut()>::new(move || {
                    let editing = if let Ok(st) = app_b.try_borrow() {
                        let kind = st.active_tool;
                        st.tab()
                            .and_then(|tab| tab.tools.get(&kind).map(|t| t.is_editing()))
                            .unwrap_or(false)
                    } else {
                        false
                    };
                    if editing {
                        rev_b += 1;
                    }
                });
                if let Some(window) = web_sys::window() {
                    let _ = window
                        .set_interval_with_callback_and_timeout_and_arguments_0(
                            cb.as_ref().unchecked_ref(),
                            265,
                        );
                }
                // Leak the closure so it stays alive for the app lifetime.
                cb.forget();
            }
            #[cfg(not(target_arch = "wasm32"))]
            { let _ = (&app_b, &mut rev_b); }
        });
    }

    // Window resize listener: clamp floating docks to viewport.
    {
        let app_r = app.clone();
        let mut rev_r = revision;
        use_hook(move || {
            #[cfg(target_arch = "wasm32")]
            {
                use wasm_bindgen::closure::Closure;
                let cb = Closure::<dyn FnMut()>::new(move || {
                    if let Some(win) = web_sys::window() {
                        let (vw, vh) = pane_area_size(&win);
                        if let Ok(mut st) = app_r.try_borrow_mut() {
                            if let Some(ref mut pl) = st.workspace_layout.pane_layout {
                                pl.on_viewport_resize(vw, vh);
                            }
                            st.workspace_layout.clamp_floating_docks(vw, vh);
                            st.workspace_layout.bump();
                            st.save_workspace_layout();
                            st.workspace_layout.mark_saved();
                        }
                        rev_r += 1;
                    }
                });
                if let Some(window) = web_sys::window() {
                    let _ = window.add_event_listener_with_callback(
                        "resize",
                        cb.as_ref().unchecked_ref(),
                    );
                }
                cb.forget();
            }
            #[cfg(not(target_arch = "wasm32"))]
            { let _ = (&app_r, &mut rev_r); }
        });
    }

    // Row 116: once the pane area exists (after the first render), lay the
    // panes out in ITS size. The first layout falls back to the window, which
    // is the area plus the menubar, so without this every pane's bottom edge
    // sat below the window. Reads no signal, so it runs once; it bumps the
    // revision only when the size differs, so it cannot loop.
    {
        let app_m = app.clone();
        let mut rev_m = revision;
        use_effect(move || {
            #[cfg(target_arch = "wasm32")]
            if let Some(win) = web_sys::window() {
                let (w, h) = pane_area_size(&win);
                let mut changed = false;
                if let Ok(mut st) = app_m.try_borrow_mut() {
                    // The shared rule (row 315): the Mac calls it at launch.
                    changed = st.workspace_layout.refit_pane_layout(w, h);
                }
                if changed {
                    rev_m += 1;
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            { let _ = (&app_m, &mut rev_m); }
        });
    }

    // Row 838: the window lost the keys (another application, another tab), so it will not
    // hear Space let go: the tool it lent the Hand for comes back now.
    {
        let app_b = app.clone();
        let mut rev_b = revision;
        use_hook(move || {
            #[cfg(target_arch = "wasm32")]
            {
                use wasm_bindgen::closure::Closure;
                let cb = Closure::<dyn FnMut()>::new(move || {
                    if app_b.try_borrow_mut().is_ok_and(|mut st| {
                        let space = st.give_back_space_tool();
                        st.give_back_key_tool(None) || space
                    }) {
                        rev_b += 1;
                    }
                });
                if let Some(window) = web_sys::window() {
                    let _ = window.add_event_listener_with_callback("blur", cb.as_ref().unchecked_ref());
                }
                cb.forget();
            }
            #[cfg(not(target_arch = "wasm32"))]
            { let _ = (&app_b, &mut rev_b); }
        });
    }

    // Session persistence: save all open documents before the page unloads.
    {
        let app_bu = app.clone();
        use_hook(move || {
            #[cfg(target_arch = "wasm32")]
            {
                use wasm_bindgen::closure::Closure;
                let app_bu = app_bu.clone();
                let cb = Closure::<dyn FnMut()>::new(move || {
                    if let Ok(st) = app_bu.try_borrow() {
                        super::session::save_session(&st.tabs, st.active_tab);
                    }
                });
                if let Some(window) = web_sys::window() {
                    let _ = window.add_event_listener_with_callback(
                        "beforeunload",
                        cb.as_ref().unchecked_ref(),
                    );
                }
                cb.forget();
            }
            #[cfg(not(target_arch = "wasm32"))]
            { let _ = &app_bu; }
        });
    }

    // Periodic auto-save: save session every 30 seconds.
    {
        let app_as = app.clone();
        use_hook(move || {
            #[cfg(target_arch = "wasm32")]
            {
                use wasm_bindgen::closure::Closure;
                let app_as = app_as.clone();
                let cb = Closure::<dyn FnMut()>::new(move || {
                    if let Ok(st) = app_as.try_borrow() {
                        super::session::save_session(&st.tabs, st.active_tab);
                    }
                });
                if let Some(window) = web_sys::window() {
                    let _ = window.set_interval_with_callback_and_timeout_and_arguments_0(
                        cb.as_ref().unchecked_ref(),
                        30_000,
                    );
                }
                cb.forget();
            }
            #[cfg(not(target_arch = "wasm32"))]
            { let _ = &app_as; }
        });
    }

    // Macro-like helper: mutate state, then bump revision to trigger repaint.
    // Use `act` for state changes (color, tool, etc.) — panels re-render.
    // Use `layout_act` for pane drag/resize — only geometry re-renders.
    //
    // Layout persistence is conditional: workspace.rs's panel/dock
    // mutators (show_panel, snap_to_dock, …) call `bump()` themselves,
    // so we only hit localStorage when `f` actually mutated the
    // layout. Without this guard every canvas event (mousedown,
    // mousemove, mouseup for tool gestures, color picks) would
    // synchronously serialize the full layout JSON and write it back
    // — measurable as ~100ms+ per event in release WASM.
    let act = {
        let app = app.clone();
        move |f: Box<dyn FnOnce(&mut AppState)>| {
            {
                let mut st = app.borrow_mut();
                f(&mut st);
                if st.workspace_layout.needs_save() {
                    st.save_workspace_layout();
                    st.workspace_layout.mark_saved();
                }
            }
            revision += 1;
        }
    };
    let act = Rc::new(RefCell::new(act));

    let layout_act = {
        let app = app.clone();
        move |f: Box<dyn FnOnce(&mut AppState)>| {
            {
                let mut st = app.borrow_mut();
                f(&mut st);
                if st.workspace_layout.needs_save() {
                    st.save_workspace_layout();
                    st.workspace_layout.mark_saved();
                }
            }
            layout_revision += 1;  // does NOT bump revision
        }
    };
    let layout_act = Rc::new(RefCell::new(layout_act));

    // Canvas-frame helper: mutate state, bump only the
    // canvas_revision signal so the repaint use_effect fires without
    // forcing every revision-subscribing component (toolbar, dock,
    // menu, etc.) to rebuild its VDOM. Used by tool mousemove
    // dispatch where the only observable change is the overlay /
    // canvas paint — panels don't depend on tool.<id>.cur_x or other
    // drag-frame scratch state, so re-rendering them every frame is
    // pure overhead.
    //
    // Anything that mutates document state, active_tool, panel
    // overrides, fill / stroke, etc. must still go through `act` so
    // panels see the change.
    let act_canvas = {
        let app = app.clone();
        move |f: Box<dyn FnOnce(&mut AppState)>| {
            {
                let mut st = app.borrow_mut();
                f(&mut st);
                // No layout save — drag-frame mutations don't touch
                // workspace_layout, and even if they did, persisting
                // mid-drag would just churn localStorage. needs_save()
                // remains true and the next `act` will pick up the
                // pending save.
            }
            canvas_revision += 1;
        }
    };
    let act_canvas = Rc::new(RefCell::new(act_canvas));

    // Provide shared state via context so child components can access them.
    use_context_provider(|| Act(act.clone()));
    use_context_provider(|| app.clone());
    use_context_provider(|| revision);

    // --- Mouse events ---

    // Row 291: the level-2 hook's `dialog()` reads this signal, which exists
    // after the hook itself was installed (a no-op without the hook's flag).
    use_hook(move || {
        #[cfg(target_arch = "wasm32")]
        {
            crate::workspace::test_hook::install_dialog(yaml_dialog);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = yaml_dialog;
        }
    });

    let on_mousedown = {
        let act = act.clone();
        move |evt: Event<MouseData>| {
            let coords = evt.data().element_coordinates();
            let cx = coords.x;
            let cy = coords.y;
            let mods = evt.data().modifiers();
            let shift = mods.shift();
            let alt = mods.alt();
            let free = mods.ctrl() || mods.meta();
            (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                // A press is on the view as it will be, and the key that lent
                // the tool has been used.
                if let Some(tab) = st.tab_mut() { tab.model.finish_glide(); }
                st.lent_key_is_used();
                // Align panel key-object intercept (Phase 2j, ALIGN.md
                // §Align To target). While the panel is in key-object
                // mode, plain canvas clicks designate / redesignate /
                // clear the key object instead of going through the
                // active tool. Shift / alt clicks are selection
                // modifiers — let them through so shift-toggle and
                // alt-drag still work in key-object mode.
                // The Gradient panel's eyedropper pick (row 198), before the
                // Align intercept, as the engine's pointer route orders them.
                if st.try_pick_gradient_stop(cx, cy) {
                    return;
                }
                if st.try_pick_drawn_color(cx, cy, shift, alt) {
                    return;
                }
                if !shift && !alt && st.try_designate_align_key_object(cx, cy) {
                    return;
                }
                let kind = st.active_tool;
                // Bridge live app-level state (fill/stroke + blob brush
                // tip params) into the tool's store before dispatch so
                // commit-effects read real values, not the tool store's
                // empty defaults (else the blob brush commits fill=None).
                // Built from &st BEFORE the mutable tab borrow below.
                let app_state = crate::workspace::dock_panel::build_tool_state_map(st);
                let facts = st.artboard_tool_facts();
                say_snapping(st, free);
                let pending = if let Some(tab) = st.tab_mut()
                    && let Some(tool) = tab.tools.get_mut(&kind) {
                        // Recorder seam hook (dormant unless armed):
                        // BEFORE dispatch, so the screen->doc capture
                        // uses the view AT this event.
                        crate::recorder::hooks::pointer_event(
                            "press", cx, cy, shift, alt, false, kind, &app_state, &tab.model,
                        );
                        tool.sync_global_state(&app_state);
                        tool.set_document_facts(&facts);
                        tool.on_press(&mut tab.model, cx, cy, shift, alt);
                        tool.drain_pending_panel_writes()
                    } else {
                        Vec::new()
                    };
                apply_pending_panel_writes(st, pending);
            }));
        }
    };

    let on_mousemove = {
        // Mousemove during a tool gesture only needs the canvas to
        // repaint (overlay tracks the cursor); panels don't depend
        // on per-frame tool scratch state. Route through act_canvas
        // so we skip the full Dioxus re-render of the toolbar / dock
        // / menu VDOM ~60 times per second during a drag.
        //
        // Caveat: if a tool's mousemove ever queues panel writes via
        // drain_pending_panel_writes, those WILL land via
        // apply_pending_panel_writes, but the panel re-render won't
        // happen until the next `act`. That's fine for current tools
        // — pending writes today are an artboard-tool selection-sync
        // that flushes on release, never mid-drag.
        let act_canvas = act_canvas.clone();
        move |evt: Event<MouseData>| {
            let coords = evt.data().element_coordinates();
            let cx = coords.x;
            let cy = coords.y;
            let mods = evt.data().modifiers();
            let shift = mods.shift();
            let alt = mods.alt();
            let free = mods.ctrl() || mods.meta();
            let dragging = evt.data().held_buttons().contains(dioxus::html::input_data::MouseButton::Primary);
            (act_canvas.borrow_mut())(Box::new(move |st: &mut AppState| {
                move_in_tool(st, cx, cy, shift, alt, free, dragging);
            }));
        }
    };

    let on_mouseup = {
        let act = act.clone();
        move |evt: Event<MouseData>| {
            let coords = evt.data().element_coordinates();
            let cx = coords.x;
            let cy = coords.y;
            let mods = evt.data().modifiers();
            let shift = mods.shift();
            let alt = mods.alt();
            let free = mods.ctrl() || mods.meta();
            let mut dialog_sig = yaml_dialog;
            (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                let kind = st.active_tool;
                let app_state = crate::workspace::dock_panel::build_tool_state_map(st);
                let facts = st.artboard_tool_facts();
                say_snapping(st, free);
                let (pending, opened) = if let Some(tab) = st.tab_mut()
                    && let Some(tool) = tab.tools.get_mut(&kind) {
                        crate::recorder::hooks::pointer_event(
                            "release", cx, cy, shift, alt, false, kind, &app_state, &tab.model,
                        );
                        tool.sync_global_state(&app_state);
                        tool.set_document_facts(&facts);
                        tool.on_release(&mut tab.model, cx, cy, shift, alt);
                        (tool.drain_pending_panel_writes(), tool.take_opened_dialog())
                    } else {
                        (Vec::new(), None)
                    };
                apply_pending_panel_writes(st, pending);
                // A dialog the tool opened (Scale's Alt-click) opens in the app's
                // dialog signal (flask STATUS §285). Its params are VALUES
                // resolved in the tool's scope, which `open_dialog` takes as such.
                open_tool_dialog(st, opened, &mut dialog_sig);
            }));
        }
    };

    let on_dblclick = {
        let act = act.clone();
        move |evt: Event<MouseData>| {
            let coords = evt.data().element_coordinates();
            let cx = coords.x;
            let cy = coords.y;
            let mut dialog_sig = yaml_dialog;
            (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                let opened = double_click_tool(st, cx, cy);
                open_tool_dialog(st, opened, &mut dialog_sig);
            }));
        }
    };

    let on_wheel = {
        // App-level wheel handling. Modifier conventions, in priority
        // order:
        //   Alt   -> zoom in/out anchored at cursor
        //   Cmd   -> horizontal pan (artboard moves L/R)
        //   Ctrl  -> vertical pan (artboard moves U/D, same as plain)
        //   none  -> vertical pan (conventional scroll)
        // Modifier-driven gestures work regardless of active tool so
        // the user gets consistent navigation everywhere.
        let act = act.clone();
        let act_canvas = act_canvas.clone();
        move |evt: Event<WheelData>| {
            let coords = evt.data().element_coordinates();
            let cx = coords.x;
            let cy = coords.y;
            let mods = evt.data().modifiers();
            let km = crate::tools::tool::KeyMods {
                shift: mods.shift(),
                ctrl: mods.ctrl(),
                alt: mods.alt(),
                meta: mods.meta(),
            };
            let delta = evt.data().delta();
            // Coalesce WheelDelta units into pixel-equivalent (dx, dy).
            // Lines / pages get conventional scale factors so the user
            // sees similar amplitude across input devices.
            use dioxus::html::geometry::WheelDelta;
            let (dx, dy) = match delta {
                WheelDelta::Pixels(p)  => (p.x, p.y),
                WheelDelta::Lines(p)   => (p.x * 16.0, p.y * 16.0),
                WheelDelta::Pages(p)   => (p.x * 800.0, p.y * 800.0),
            };
            if km.alt {
                // Alt + wheel: zoom in (wheel up, dy < 0) or out
                // (wheel down, dy > 0), anchored at the cursor.
                evt.prevent_default();
                let action = if dy < 0.0 { "zoom_in" } else { "zoom_out" };
                (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                    let mut params = serde_json::Map::new();
                    params.insert("anchor_x".into(), serde_json::json!(cx));
                    params.insert("anchor_y".into(), serde_json::json!(cy));
                    crate::interpreter::renderer::dispatch_action(action, &params, st);
                }));
                return;
            }
            if km.meta {
                // Cmd + wheel: horizontal pan. Wheel-down conventionally
                // scrolls content up; the horizontal analogue scrolls
                // content left, i.e. view_offset_x decreases by dy.
                evt.prevent_default();
                (act_canvas.borrow_mut())(Box::new(move |st: &mut AppState| {
                    if let Some(tab) = st.tab_mut() {
                        tab.model.finish_glide();
                        tab.model.view_offset_x -= dy;
                    }
                }));
                return;
            }
            // No modifier OR Ctrl: vertical pan. Plain wheel mirrors
            // Ctrl+wheel since that matches the conventional "scroll"
            // behavior users expect from a mouse wheel.
            evt.prevent_default();
            (act_canvas.borrow_mut())(Box::new(move |st: &mut AppState| {
                if let Some(tab) = st.tab_mut() {
                    tab.model.finish_glide();
                    tab.model.view_offset_y -= dy;
                }
            }));
        }
    };


    // --- Keyboard events ---
    let on_keydown =
        make_keydown_handler(act.clone(), app.clone(), revision, yaml_dialog);
    let on_keyup = make_keyup_handler(act.clone(), app.clone());

    // Dock drag-and-drop state.
    let mut drag_source = use_signal(|| Option::<super::workspace::DragPayload>::None);
    let mut drop_target_sig = use_signal(|| Option::<super::workspace::DropTarget>::None);
    let mut was_dropped = use_signal(|| false);
    let mut last_drag_pos = use_signal(|| (0.0f64, 0.0f64));
    // Floating dock title bar drag (dock_id, offset_x, offset_y).
    let mut title_drag = use_signal(|| Option::<(super::workspace::DockId, f64, f64)>::None);
    // Provide drag state via context for dock_panel components.
    use_context_provider(|| DragState {
        drag_source,
        drop_target: drop_target_sig,
        was_dropped,
        last_drag_pos,
        title_drag,
        layout_revision,
    });


    // Pane drag-and-drop state.
    // (pane_id, offset_x, offset_y)
    let mut pane_drag = use_signal(|| Option::<(super::workspace::PaneId, f64, f64)>::None);
    // (snap_idx, start_coord)
    let mut border_drag = use_signal(|| Option::<(usize, f64)>::None);
    // Pane edge resize: (pane_id, edge, start_mouse_x, start_mouse_y, start_pane_width, start_pane_height, start_pane_x, start_pane_y)
    let mut pane_resize = use_signal(|| Option::<(super::workspace::PaneId, super::workspace::EdgeSide, f64, f64, f64, f64, f64, f64)>::None);
    // Snap preview lines shown during drag
    let mut snap_preview = use_signal(Vec::<super::workspace::SnapConstraint>::new);

    // Read both signals to trigger re-render on state OR layout changes.
    let _ = revision();
    let _ = layout_revision();

    // Ensure pane layout exists and repair snaps once on init.
    {
        let mut st = app.borrow_mut();
        if st.workspace_layout.pane_layout.is_none() {
            #[cfg(target_arch = "wasm32")]
            {
                if let Some(win) = web_sys::window() {
                    let (vw, vh) = pane_area_size(&win);
                    st.workspace_layout.ensure_pane_layout(vw, vh);
                    if let Some(ref mut pl) = st.workspace_layout.pane_layout {
                        pl.repair_snaps(vw, vh);
                    }
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                st.workspace_layout.ensure_pane_layout(1000.0, 700.0);
                if let Some(ref mut pl) = st.workspace_layout.pane_layout {
                    pl.repair_snaps(1000.0, 700.0);
                }
            }
        }
    }

    let active_tool = app.borrow().active_tool;
    let fill_on_top = app.borrow().fill_on_top;

    // Compute fill/stroke display state for toolbar widget.
    let (fs_fill_summary, fs_stroke_summary, fs_default_fill, fs_default_stroke) = {
        let st = app.borrow();
        let (fill_sum, stroke_sum, df, ds) = if let Some(tab) = st.tab() {
            let doc = tab.model.document();
            (
                st.active_fill_summary(),
                selection_stroke_summary(doc),
                tab.model.default_fill,
                tab.model.default_stroke,
            )
        } else {
            (FillSummary::NoSelection, StrokeSummary::NoSelection, None, Some(Stroke::new(Color::BLACK, 1.0)))
        };
        (fill_sum, stroke_sum, df, ds)
    };

    // Per-frame cursor: tools may override (e.g. Type tool returns the
    // text-insertion SVG when hovering text, and "none" while editing).
    // Yaml tools declare semantic cursor names (e.g. `open_hand`,
    // `arrow`) that aren't valid CSS — translate them at this boundary
    // so the browser sees a real CSS cursor keyword. Without this,
    // Hand-idle and Selection-idle render with no `cursor:` value the
    // browser recognizes, falling back to the platform default.
    let canvas_cursor: String = canvas_cursor_css(&app.borrow());
    // --- Tab bar ---
    let borrowed = app.borrow();
    // Row 302: each tab and its close button carry the ids the engine's plan
    // gives them (`canvas_tab_<i>`, `canvas_tab_close_<i>`), resolved from the
    // spec's `canvas_tab_bar` templates; a withheld id ("") sets no attribute.
    let tab_ids = crate::interpreter::workspace::canvas_tab_ids(
        &borrowed.tabs.iter().map(|t| (t.model.filename.clone(), t.model.is_modified())).collect::<Vec<_>>());
    let tab_info: Vec<(usize, String, bool, Option<String>, Option<String>)> = borrowed.tabs.iter().enumerate().map(|(i, tab)| {
        // Row 115: the label is the spec's (layout.yaml `canvas_tab_bar`),
        // which marks a modified document "name *".
        let label = crate::interpreter::workspace::canvas_tab_label(&tab.model.filename, tab.model.is_modified());
        let (tab_id, close_id) = tab_ids.get(i).cloned().unwrap_or_default();
        let nonempty = |s: String| if s.is_empty() { None } else { Some(s) };
        (i, label, i == borrowed.active_tab, nonempty(tab_id), nonempty(close_id))
    }).collect();
    let has_tabs = !borrowed.tabs.is_empty();
    drop(borrowed);

    let tab_buttons: Vec<Result<VNode, RenderError>> = tab_info.iter().map(|(i, name, is_active, tab_id, close_id)| {
        let idx = *i;
        let (tab_id, close_id) = (tab_id.clone(), close_id.clone());
        let act = act.clone();
        let bg = if *is_active { THEME_BG_TAB } else { THEME_BG_TAB_INACTIVE };
        let border_bottom = if *is_active { THEME_BG_TAB } else { THEME_BORDER };
        let display_name = name.clone();
        rsx! {
            div {
                key: "tab-{idx}",
                id: tab_id,
                style: "display:inline-flex; align-items:center; padding:4px 8px; margin-right:1px; background:{bg}; border-width:1px; border-bottom-width:2px; border-style:solid; border-top-color:{THEME_BORDER}; border-right-color:{THEME_BORDER}; border-bottom-color:{border_bottom}; border-left-color:{THEME_BORDER}; cursor:pointer; font-size:12px; color:{THEME_TEXT}; user-select:none;",
                onclick: move |_| {
                    let act = act.clone();
                    (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                        st.show_tab(idx);
                    }));
                },
                span { "{display_name}" }
                {
                    let act2 = act.clone();
                    let app_for_close = app.clone();
                    rsx! {
                        span {
                            id: close_id,
                            style: "margin-left:6px; color:{THEME_TEXT_BUTTON}; cursor:pointer; font-size:14px; line-height:1;",
                            onclick: move |evt: Event<MouseData>| {
                                evt.stop_propagation();
                                // Through the YAML `close_tab`, so an edited
                                // tab asks to save before it closes.
                                let deferred = Rc::new(RefCell::new(Vec::new()));
                                let out = deferred.clone();
                                (act2.borrow_mut())(Box::new(move |st: &mut AppState| {
                                    *out.borrow_mut() = crate::interpreter::renderer::request_close_tab(st, idx);
                                }));
                                let mut sig = yaml_dialog;
                                let effects = deferred.borrow().clone();
                                crate::interpreter::renderer::apply_deferred_dialog_effects(
                                    &effects, &app_for_close, &mut sig);
                            },
                            "\u{00d7}"
                        }
                    }
                }
            }
        }
    }).collect();

    // --- Menu bar signals ---
    let mut open_menu = use_signal(|| Option::<String>::None);
    let workspace_submenu_open = use_signal(|| false);
    let appearance_submenu_open = use_signal(|| false);
    // color_picker_state removed — color picker now uses YAML dialog system
    // (yaml_dialog signal is created earlier, before the keyboard handler).
    use_context_provider(|| crate::interpreter::dialog_view::DialogCtx(yaml_dialog));
    use_context_provider(|| crate::interpreter::timer::TimerCtx(
        std::rc::Rc::new(std::cell::RefCell::new(std::collections::HashMap::new()))
    ));

    // --- Panel menu context ---
    let mut panel_menu_sig = use_signal(|| None);
    use_context_provider(|| PanelMenuState { open: panel_menu_sig });
    use_context_provider(|| MenuBarState { open_menu });

    // --- Build dock nodes ---
    use super::workspace::{DockEdge, DockId, DropTarget};
    #[cfg(target_arch = "wasm32")]
    use super::workspace::WorkspaceLayout;

    let layout_snapshot = app.borrow().workspace_layout.clone();
    let right_dock = layout_snapshot.anchored_dock(DockEdge::Right);
    let dock_collapsed = right_dock.is_none_or(|d| d.collapsed);
    let dock_id = right_dock.map_or(DockId(0), |d| d.id);

    // Dock collapse toggle
    let _dock_toggle_label = if dock_collapsed { "\u{25C0}" } else { "\u{25B6}" };

    // Snap indicator: show a highlight on the edge being targeted during drag
    let snap_edge = match drop_target_sig() {
        Some(DropTarget::Edge(edge)) => Some(edge),
        _ => None,
    };
    let snap_left = if snap_edge == Some(DockEdge::Left) { "4px solid #4a90d9" } else { "none" };
    let snap_right = if snap_edge == Some(DockEdge::Right) { "4px solid #4a90d9" } else { "none" };
    let snap_bottom = if snap_edge == Some(DockEdge::Bottom) { "4px solid #4a90d9" } else { "none" };

    // --- Pane positions ---
    use super::workspace::{PaneKind, PaneId, EdgeSide, SnapTarget, PaneLayout};

    let pane_snapshot = layout_snapshot.pane_layout.clone();
    let canvas_maximized = pane_snapshot.as_ref().is_some_and(|pl| pl.canvas_maximized);

    let (tx, ty, tw, th, toolbar_z) = pane_snapshot.as_ref()
        .and_then(|pl| pl.pane_by_kind(PaneKind::Toolbar).map(|p| {
            let z = pl.pane_z_index(p.id);
            // When canvas is maximized, toolbar floats on top
            let z = if canvas_maximized { z + 50 } else { z };
            (p.x, p.y, p.width, p.height, z)
        }))
        .unwrap_or((0.0, 0.0, 72.0, 700.0, 0));
    let toolbar_pane_id = pane_snapshot.as_ref()
        .and_then(|pl| pl.pane_by_kind(PaneKind::Toolbar))
        .map(|p| p.id)
        .unwrap_or(PaneId(0));
    let toolbar_config = pane_snapshot.as_ref()
        .and_then(|pl| pl.pane_by_kind(PaneKind::Toolbar))
        .map(|p| p.config.clone())
        .unwrap_or_else(|| super::workspace::PaneConfig::for_kind(PaneKind::Toolbar));

    let (cx, cy, cw, ch, canvas_z) = pane_snapshot.as_ref()
        .and_then(|pl| pl.pane_by_kind(PaneKind::Canvas).map(|p| {
            if canvas_maximized {
                (0.0, 0.0, pl.viewport_width, pl.viewport_height, 0)
            } else {
                (p.x, p.y, p.width, p.height, pl.pane_z_index(p.id))
            }
        }))
        .unwrap_or((72.0, 0.0, 688.0, 700.0, 0));
    let canvas_pane_id = pane_snapshot.as_ref()
        .and_then(|pl| pl.pane_by_kind(PaneKind::Canvas))
        .map(|p| p.id)
        .unwrap_or(PaneId(1));
    let canvas_config = pane_snapshot.as_ref()
        .and_then(|pl| pl.pane_by_kind(PaneKind::Canvas))
        .map(|p| p.config.clone())
        .unwrap_or_else(|| super::workspace::PaneConfig::for_kind(PaneKind::Canvas));
    let canvas_border = if canvas_maximized { 0 } else { 1 };

    // WORKSPACE.md §"Anchored Docks by Edge": the Left column and the Bottom
    // row are cut from the canvas pane's rectangle, and the canvas is drawn
    // in what remains (rules 2–5, 8). The pane itself keeps its geometry, so
    // its drag and resize handles below still read `cx`/`cy`/`cw`/`ch`.
    let edge_rects = layout_snapshot.edge_dock_rects();
    let (ccx, ccy, ccw, cch) = edge_rects
        .map_or((cx, cy, cw, ch), |r| (r.canvas.x, r.canvas.y, r.canvas.w, r.canvas.h));
    // Rule 7: above the canvas, below every floating dock (z 900 and up).
    let edge_dock_style = |r: super::edge_dock::EdgeRect| format!(
        "position:absolute; left:{}px; top:{}px; width:{}px; height:{}px; z-index:800; \
         display:flex; overflow:hidden; background-color:{THEME_BG}; border-width:1px; border-style:solid; border-top-color:{THEME_BORDER}; border-right-color:{THEME_BORDER}; border-bottom-color:{THEME_BORDER}; border-left-color:{THEME_BORDER}; \
         box-sizing:border-box;",
        r.x, r.y, r.w, r.h,
    );
    let left_dock_style: Option<String> = edge_rects.and_then(|r| r.left).map(|r|
        format!("{} flex-direction:column; {}", edge_dock_style(r), dock_scroll_y()));
    let edge_dock_left_key = "edge-dock-left";
    let edge_dock_bottom_key = "edge-dock-bottom";
    let bottom_dock_style: Option<String> = edge_rects.and_then(|r| r.bottom).map(|r|
        format!("{} flex-direction:row;", edge_dock_style(r)));

    let collapsed_dock_width = 36.0;
    let (dx, dy, dw, dh, dock_z) = pane_snapshot.as_ref()
        .and_then(|pl| pl.pane_by_kind(PaneKind::Dock).map(|p| {
            let z = pl.pane_z_index(p.id);
            let z = if canvas_maximized { z + 50 } else { z };
            if dock_collapsed {
                // Anchor collapsed dock at its right edge
                let right = p.x + p.width;
                (right - collapsed_dock_width, p.y, collapsed_dock_width, p.height, z)
            } else {
                (p.x, p.y, p.width, p.height, z)
            }
        }))
        .unwrap_or((760.0, 0.0, 240.0, 700.0, 0));
    let dock_pane_id = pane_snapshot.as_ref()
        .and_then(|pl| pl.pane_by_kind(PaneKind::Dock))
        .map(|p| p.id)
        .unwrap_or(PaneId(2));
    let dock_config = pane_snapshot.as_ref()
        .and_then(|pl| pl.pane_by_kind(PaneKind::Dock))
        .map(|p| p.config.clone())
        .unwrap_or_else(|| super::workspace::PaneConfig::for_kind(PaneKind::Dock));

    // Collect shared border positions for rendering drag handles
    // Each entry: (snap_idx, x, y, w, h, cursor_css)
    let shared_borders: Vec<(usize, f64, f64, f64, f64, String)> = pane_snapshot.as_ref().map(|pl| {
        let mut borders = Vec::new();
        for (i, snap) in pl.snaps.iter().enumerate() {
            let (other_id, other_edge) = match snap.target {
                SnapTarget::Pane(pid, oe) => (pid, oe),
                _ => continue,
            };
            let is_vertical = snap.edge == EdgeSide::Right && other_edge == EdgeSide::Left;
            let is_horizontal = snap.edge == EdgeSide::Bottom && other_edge == EdgeSide::Top;
            if !is_vertical && !is_horizontal { continue; }
            let pane_a = match pl.pane(snap.pane) { Some(p) => p, None => continue };
            let pane_b = match pl.pane(other_id) { Some(p) => p, None => continue };
            // Skip borders where both panes are fixed-width (not draggable)
            if pane_a.config.fixed_width && pane_b.config.fixed_width { continue; }
            // Skip stale snaps where edges have separated
            if is_vertical && (pane_a.x + pane_a.width - pane_b.x).abs() > 1.0 { continue; }
            if is_horizontal && (pane_a.y + pane_a.height - pane_b.y).abs() > 1.0 { continue; }
            if is_vertical {
                let bx = pane_a.x + pane_a.width;
                let by = pane_a.y.max(pane_b.y);
                let bh = (pane_a.y + pane_a.height).min(pane_b.y + pane_b.height) - by;
                if bh > 0.0 { borders.push((i, bx - 3.0, by, 6.0, bh, "col-resize".to_string())); }
            } else {
                let by = pane_a.y + pane_a.height;
                let bx = pane_a.x.max(pane_b.x);
                let bw = (pane_a.x + pane_a.width).min(pane_b.x + pane_b.width) - bx;
                if bw > 0.0 { borders.push((i, bx, by - 3.0, bw, 6.0, "row-resize".to_string())); }
            }
        }
        borders
    }).unwrap_or_default();

    // Snap preview lines: (x, y, width, height)
    let snap_lines: Vec<(f64, f64, f64, f64)> = snap_preview().iter().filter_map(|snap| {
        let pl = pane_snapshot.as_ref()?;
        let pane = pl.pane(snap.pane)?;
        let coord = PaneLayout::pane_edge_coord(pane, snap.edge);
        match snap.edge {
            EdgeSide::Left | EdgeSide::Right => Some((coord - 2.0, pane.y, 4.0, pane.height)),
            EdgeSide::Top | EdgeSide::Bottom => Some((pane.x, coord - 2.0, pane.width, 4.0)),
        }
    }).collect();

    rsx! {
        document::Link {
            rel: "icon",
            r#type: "image/png",
            sizes: "32x32",
            href: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAYAAABzenr0AAAACXBIWXMAAAsTAAALEwEAmpwYAAACi0lEQVR4nOXWXYhVVRQH8F85fqZQpiA65IOSBPkyDyIpipI4BKYvRpSgQZBmQYoQFCn6ICqCAwq+iCIU2FggKEhEkBYjgvQiGAgZDhIiqFNZieVc2bAObA5n7twZ594R+sPm7HP2Onv919rrY/M/wcTRVL4I93GiWQrmYXqd9VOo4T88N5KKx+M73EQfNlbIzMS/QSCN1Y+rdBbmxHx9EGjDi7iHCSX545nyNLoeR/ku3MZv+BKb4ylc+w8mZ/Kvoj8U/xHPi40qW4df0Yt38AL+wvNh5WWswTV8g6sl617CnVD6M7bE/E88NZjy9vh5ITpivjyez4TMD1iFKXgDS7EgjqgjvFQL0h2xXhxDMqYuFuOn7L0HK9Ad38/jUim3P4zN+8LKNH+A12J9Rkams5HovoaD4dbesHwMVuJ1PFv650Ap2Poy5cLt92PtXQ1gFnZjT4XL9sRGeyPQzuBhprwnsqKMX2L9Ew1kami2PQuctiy4yiPVg/fDU1X4caipuCPb/HjkfHG++UiWfZQF6EA4G/Kf1xN6M1x6JTuzqpFiZD9ewdMNGvRV/FvUjkp0VSjrD0JH8R7mGx6+iP1ODoXAQ3yPnZH3KZ2Gi+7Y8+t6Qttwq47ra1H1kjc2YPYQCBRdMREZFNOwJFx+CBei1lcRSvX9g1IfqMK3IX/EMDE2ynPK43NR6XIidyNzJg3w/+WQ22eEMAVvRzMqul4a17GsQr442o81AfOzICtuP1tL5b2olm9pIjpxIyNSWPty9i0dY1MxM7ploTC167XZe73744hhalxEatE7jsU8eadlmIu/S5lyWovxaYnAZ60mMBm/ZwTSbavlOJzdD8eNBoH26AObRkO5Jx6PAEOB3bAxAGnpAAAAAElFTkSuQmCC"
        }
        // The vendored Bootstrap stylesheet is NOT declared here: it goes
        // into <head> once at mount via `install_vendor_stylesheet`, which
        // keeps it ahead of this block in the cascade without handing a
        // 200 KB child to an insert-once head component on every render
        // (see that function for the warning this avoids).
        style { r#"
            /* Anchor the base font-size at 12px so panel widgets inherit
               consistently. Bootstrap defaults body to 1rem (16px), which
               makes form inputs render large while labels (which set
               font_size explicitly via YAML) look right — see the
               UNIT_INPUTS visual on stroke.yaml dash/gap row. */
            html, body {{ margin: 0; padding: 0; overflow: hidden; width: 100%; height: 100%; font-family: sans-serif; font-size: 12px; }}
            #main {{ height: 100%; }}
            .jas-menu-title:hover {{ background: {THEME_BG_ACTIVE}; }}
            .jas-menu-item:hover {{ background: {THEME_BG_ACTIVE}; }}
            .jas-dock-group {{ transition: max-height 0.15s ease, opacity 0.15s ease; }}
            .jas-dock {{ transition: width 0.15s ease; }}
            .jas-floating-dock {{ transition: opacity 0.15s ease; }}
            .jas-border-handle {{ background: transparent; }}
            .jas-border-handle:hover {{ background: rgba(74,144,217,0.3); }}
            .jas-border-handle:active {{ background: rgba(74,144,217,0.5); }}
            .jas-icon-toggle:hover {{ background: {THEME_BG_ACTIVE}; }}
            /* icon_button checked highlight. Driving it from a stylesheet
               rule keyed on the data-checked attribute (with the resolved
               color carried in the --jas-check-bg custom property) keeps the
               highlight reactive WITHOUT baking a background into the widget's
               multi-segment inline style — so a toggle flips one attribute on
               a stable node and Dioxus never has to remount to land it
               (CHAINGLOW). Unchecked → the rule un-matches → no highlight.
               The background lift alone (button_checked sits only ~20/channel
               off pane_bg in every appearance) reads far too subtly, so the
               checked state ALSO paints a 2px INSET ring in the theme ACCENT
               — the app's own strongest signal color, well clear of pane_bg in
               Dark/Medium/Light — making "checked" unmistakable (CHAINPOLISH).
               Inset box-shadow (not outline) so it never collides with the
               :focus outline and survives parents with overflow:hidden. */
            .jas-icon-button[data-checked="true"] {{ background: var(--jas-check-bg, {THEME_BG_ACTIVE}); box-shadow: inset 0 0 0 2px var(--jas-accent, #4a90d9); }}
            /* Swatches / brushes tile hover — subtle accent ring;
               selection outline is set inline by render_color_swatch
               and wins via the inline style precedence. */
            .jas-swatch-tile:hover {{ outline: 1px solid var(--jas-accent, #4a90d9); outline-offset: -1px; }}
            /* A text button (Make Mask, a dialog's OK and Cancel) wears the
               theme. With no rule it was the browser's own, white in a dark
               panel (row 666). A spec's own style wins, being inline. */
            .jas-text-button {{ background-color: var(--jas-button-checked, #505050); color: var(--jas-text, #ccc); border: 1px solid var(--jas-border, #555); border-radius: 4px; padding: 2px 10px; }}
            .jas-text-button:hover {{ border-color: var(--jas-accent, #4a90d9); }}
            /* A field or a list that cannot be used is grey, as a button is
               (the Gradient panel with only a text selected). A checkbox is
               dimmed with its label, in its own style. */
            input:not([type="checkbox"]):disabled, select:disabled {{ opacity: 0.4; }}
            /* The open lock of an unlocked Layers row (LAYERS.md, A row): its
               place takes the press, and it shows under the pointer. */
            .jas-open-lock > div {{ opacity: 0; }}
            [id^="lp_row_"]:hover .jas-open-lock > div, .jas-open-lock:focus > div {{ opacity: 1; }}
            /* Keyboard focus ring for icon-buttons, plain buttons,
               number-inputs, and any widget that opts in with
               class="jas-focusable" — shown for KEYBOARD navigation ONLY.
               Gated on the document root's data-input-modality attribute
               (set by INPUT_MODALITY_JS: "keyboard" on a keydown, "mouse"
               on a pointerdown). Plain `:focus` also fired this ring on
               mouse clicks, so a click read as the CHECKED state — an entire
               debugging round was lost to focus masquerading as state
               (CHAINPOLISH). `:focus-visible` was tried and rejected: several
               panels nest the button inside containers that strip focus
               before the browser's heuristic registers keyboard modality —
               hence the explicit modality attribute instead. outline-offset
               is negative so the ring renders INSIDE the button's box,
               surviving parents with overflow:hidden and not colliding with
               adjacent buttons in tight rows. */
            :root[data-input-modality="keyboard"] .jas-focusable:focus {{ outline: 2px solid var(--jas-accent, #4a90d9) !important; outline-offset: -2px !important; }}
        "#  }
        div {
            // The app's own keyboard surface: this wrapper owns the key
            // handlers, and focus lands here whenever the user clicks the
            // canvas or any non-focusable chrome. The id is what lets
            // `keyboard::focus_on_app_surface` tell "the app has focus" from
            // "a widget inside the app has focus" — a <button> keeps its own
            // native Enter activation, this surface has none to keep.
            // Row 747: Tab stops here, so it has a role and a name; without
            // them a screen reader is given all the text of the window.
            id: "{APP_ROOT_ID}",
            role: "group",
            "aria-label": app_name(),
            tabindex: "0",
            onkeydown: on_keydown,
            onkeyup: on_keyup,
            onmousemove: {
                let layout_act = layout_act.clone();
                let app = app.clone();
                move |evt: Event<MouseData>| {
                    let coords = evt.data().page_coordinates();
                    // Floating dock title bar drag
                    if let Some((fid, off_x, off_y)) = title_drag() {
                        (layout_act.borrow_mut())(Box::new(move |st: &mut AppState| {
                            st.workspace_layout.set_floating_position(fid, coords.x - off_x, coords.y - off_y);
                        }));
                        return;
                    }
                    // 3d-2 DEVIATION (deferred, OP_LOG.md §12 Fork 5): the live
                    // pane-drag / border-drag / edge-resize blocks below keep their
                    // DIRECT `pl.<verb>()` calls and are NOT routed through
                    // `layout_apply`. Each interleaves the dispatcher verb
                    // (`set_pane_position`, `resize_pane`) with NON-verb work on the
                    // same `&mut pl` borrow within one frame — detect_snaps +
                    // align_to_snaps after a move, or the Left/Top resize branches
                    // that re-borrow `pl.pane_mut` to clamp width and reposition x/y
                    // together. A serialized op-per-step would either lose that
                    // single-borrow interleave or fire a verb plus a second mutation
                    // the dispatcher has no arm for. Routing them needs a
                    // compound/batched op shape; deferred. (The discrete, single-
                    // mutation pane verbs — hide_pane, bring_pane_to_front,
                    // toggle_canvas_maximized — ARE routed at their click sites.)
                    // Pane drag (move with live snapping)
                    if let Some((pid, off_x, off_y)) = pane_drag() {
                        let new_x = coords.x - off_x;
                        let new_y = coords.y - off_y;
                        (layout_act.borrow_mut())(Box::new(move |st: &mut AppState| {
                            if let Some(ref mut pl) = st.workspace_layout.pane_layout {
                                // Move to raw mouse position first
                                pl.set_pane_position(pid, new_x, new_y);
                                // Detect snaps at raw position
                                let vw = pl.viewport_width;
                                let vh = pl.viewport_height;
                                let preview = pl.detect_snaps(pid, vw, vh);
                                // If snaps found, align pane to snap targets immediately
                                if !preview.is_empty() {
                                    pl.align_to_snaps(pid, &preview, vw, vh);
                                }
                                snap_preview.set(preview);
                            }
                        }));
                        return;
                    }
                    // Shared border drag
                    if let Some((snap_idx, start_coord)) = border_drag() {
                        // Read snap direction from live state (not stale snapshot)
                        let is_vert = {
                            let st = app.borrow();
                            st.workspace_layout.pane_layout.as_ref()
                                .and_then(|pl| pl.snaps.get(snap_idx))
                                .map(|s| s.edge == EdgeSide::Right)
                                .unwrap_or(true)
                        };
                        let delta = if is_vert { coords.x - start_coord } else { coords.y - start_coord };
                        let new_start = if is_vert { coords.x } else { coords.y };
                        border_drag.set(Some((snap_idx, new_start)));
                        (layout_act.borrow_mut())(Box::new(move |st: &mut AppState| {
                            if let Some(ref mut pl) = st.workspace_layout.pane_layout {
                                pl.drag_shared_border(snap_idx, delta);
                            }
                        }));
                        return;
                    }
                    // Pane edge resize
                    if let Some((pid, edge, start_mx, start_my, start_w, start_h, start_px, start_py)) = pane_resize() {
                        (layout_act.borrow_mut())(Box::new(move |st: &mut AppState| {
                            if let Some(ref mut pl) = st.workspace_layout.pane_layout {
                                let dx = coords.x - start_mx;
                                let dy = coords.y - start_my;
                                match edge {
                                    EdgeSide::Right => {
                                        pl.resize_pane(pid, start_w + dx, start_h);
                                    }
                                    EdgeSide::Left => {
                                        let new_w = (start_w - dx).max(
                                            pl.pane(pid).map(|p| p.config.min_width).unwrap_or(200.0)
                                        );
                                        let actual_dx = start_w - new_w;
                                        if let Some(p) = pl.pane_mut(pid) {
                                            p.x = start_px + actual_dx;
                                            p.width = new_w;
                                        }
                                    }
                                    EdgeSide::Bottom => {
                                        pl.resize_pane(pid, start_w, start_h + dy);
                                    }
                                    EdgeSide::Top => {
                                        let new_h = (start_h - dy).max(
                                            pl.pane(pid).map(|p| p.config.min_height).unwrap_or(200.0)
                                        );
                                        let actual_dy = start_h - new_h;
                                        if let Some(p) = pl.pane_mut(pid) {
                                            p.y = start_py + actual_dy;
                                            p.height = new_h;
                                        }
                                    }
                                }
                            }
                        }));
                    }
                }
            },
            onmouseup: {
                let act = act.clone();
                move |_| {
                    // Finalize pane drag: apply snaps
                    if let Some((pid, _, _)) = pane_drag() {
                        let preview = snap_preview();
                        if !preview.is_empty() {
                            (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                                if let Some(ref mut pl) = st.workspace_layout.pane_layout {
                                    let vw = pl.viewport_width;
                                    let vh = pl.viewport_height;
                                    pl.apply_snaps(pid, preview, vw, vh);
                                }
                            }));
                        }
                        snap_preview.set(vec![]);
                    }
                    pane_drag.set(None);
                    border_drag.set(None);
                    pane_resize.set(None);
                    title_drag.set(None);
                }
            },
            ondragover: move |evt: Event<DragData>| {
                // Track drag position and detect edge snapping
                let coords = evt.data().page_coordinates();
                last_drag_pos.set((coords.x, coords.y));
                // Snap-to-dock: near a screen edge the target is that edge;
                // away from every edge an edge target is cleared, so only a
                // DROP in the band snaps (root_dragover_target).
                #[cfg(target_arch = "wasm32")]
                {
                    if let Some(win) = web_sys::window() {
                        let vw = win.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(1000.0);
                        let vh = win.inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(700.0);
                        let near = WorkspaceLayout::is_near_edge(coords.x, coords.y, vw, vh);
                        let cur = *drop_target_sig.peek();
                        let next = super::workspace::root_dragover_target(cur, near);
                        if next != cur {
                            drop_target_sig.set(next);
                        }
                    }
                }
            },
            // Dock-tab dragend handler at the app level. The dock-tab
            // div fires ondragstart, which writes drag_source — that
            // signal write triggers a dock_panel re-render, which
            // destroys the source DOM element before the user
            // releases. The element-bound ondragend then never fires.
            // Binding here at the always-mounted root catches the
            // bubbled event regardless of source-element lifecycle.
            // Dock-tab dragend handler at the app-level container.
            // Bound here (not on the source tab) because the dock_panel
            // re-renders mid-drag when ondragstart writes drag_source,
            // which would destroy a source-bound listener. peek() in
            // build_dock_groups now suppresses that re-render, but the
            // app-level binding is still preferable since it gives a
            // single canonical drop site.
            ondragend: {
                let act = act.clone();
                move |_| {
                    use super::workspace::DragPayload;
                    if !was_dropped() {
                        if let Some(payload) = drag_source() {
                            // The pointer is in window coordinates; a floating dock
                            // is placed in the pane area's frame (row 118). The snap
                            // band already decided `cur_tgt` in the window's frame,
                            // which is flush with the area on every band's side.
                            let (px, py) = last_drag_pos();
                            #[cfg(target_arch = "wasm32")]
                            let (ox, oy) = web_sys::window().map(|w| pane_area_origin(&w)).unwrap_or((0.0, 0.0));
                            #[cfg(not(target_arch = "wasm32"))]
                            let (ox, oy) = (0.0, 0.0);
                            let (x, y) = (px - ox, py - oy);
                            let cur_tgt = drop_target_sig();
                            // 3d-2 DEVIATION (deferred, OP_LOG.md §12 Fork 5): the
                            // `detach_group` calls below are NOT routed through
                            // `layout_apply`. This is the SAME re-borrow / target-
                            // interleave class as the `set_pane_position` /
                            // `resize_pane` drag sites in `onmousemove` — the detach
                            // verb returns the new floating-dock id (`fid`), which
                            // this closure immediately consumes to chain
                            // `snap_to_edge(fid, edge)` in the same borrow. The
                            // `layout_apply` `detach_group` arm discards that return
                            // (the corpus only exercises the unsnapped detach), so
                            // routing here would drop the `fid` the edge-snap needs.
                            // Promoting it requires the dispatcher to surface the
                            // result (an op-return / two-op pattern) — deferred with
                            // the drag sites. `detach_panel` is intentionally not a
                            // dispatcher verb at all, so it is out of scope here.
                            (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                                let _result = match payload {
                                    DragPayload::Panel(addr) => {
                                        if let Some(DropTarget::Edge(edge)) = cur_tgt {
                                            if let Some(fid) = st.workspace_layout.detach_panel(addr, x, y) {
                                                st.workspace_layout.snap_to_edge(fid, edge);
                                                Some(fid)
                                            } else { None }
                                        } else {
                                            st.workspace_layout.detach_panel(addr, x, y)
                                        }
                                    }
                                    DragPayload::Group(addr) => {
                                        if let Some(DropTarget::Edge(edge)) = cur_tgt {
                                            if let Some(fid) = st.workspace_layout.detach_group(addr, x, y) {
                                                st.workspace_layout.snap_to_edge(fid, edge);
                                                Some(fid)
                                            } else { None }
                                        } else {
                                            st.workspace_layout.detach_group(addr, x, y)
                                        }
                                    }
                                };
                            }));
                        }
                    }
                    drag_source.set(None);
                    drop_target_sig.set(None);
                    was_dropped.set(false);
                }
            },
            style: "position:relative; width:100%; height:100%; overflow:hidden; outline:none; font-family:sans-serif; background-color:{THEME_BG_DARK}; border-left:{snap_left}; border-right:{snap_right}; border-bottom:{snap_bottom}; box-sizing:border-box; display:flex; flex-direction:column;",

            // ===== Menu bar (full width, top of window) =====
            MenuBarView {
                workspace_submenu_open,
                appearance_submenu_open,
            }

            // ===== Pane container (fills remaining space) =====
            div {
                id: PANE_AREA_ID,
                style: "flex:1; position:relative; overflow:hidden;",

            // ===== Toolbar pane (position:absolute) =====
            if pane_snapshot.as_ref().is_some_and(|pl| pl.is_pane_visible(PaneKind::Toolbar)) {
            div {
                style: "position:absolute; left:{tx}px; top:{ty}px; width:{tw}px; height:{th}px; z-index:{toolbar_z}; display:flex; flex-direction:column; overflow:hidden; background-color:{THEME_BG}; border-width:1px; border-style:solid; border-top-color:{THEME_BORDER}; border-right-color:{THEME_BORDER}; border-bottom-color:{THEME_BORDER}; border-left-color:{THEME_BORDER}; box-sizing:border-box;",
                onmousedown: {
                    let act = act.clone();
                    move |_| {
                        open_menu.set(None);
                        panel_menu_sig.set(None);
                        (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                            crate::workspace::layout_apply::layout_apply(
                                &mut st.workspace_layout,
                                &crate::workspace::layout_apply::op_bring_pane_to_front(toolbar_pane_id),
                            );
                        }));
                    }
                },

                // Title bar
                div {
                    style: "height:20px; min-height:20px; cursor:grab; background-color:{THEME_BG_DARK}; flex-shrink:0; display:flex; align-items:center; padding:0 4px; user-select:none;",
                    onmousedown: move |evt: Event<MouseData>| {
                        evt.stop_propagation();
                        let coords = evt.data().page_coordinates();
                        pane_drag.set(Some((toolbar_pane_id, coords.x - tx, coords.y - ty)));
                    },
                    div { style: "flex:1;" }
                    {
                        let act = act.clone();
                        rsx! {
                            div {
                                style: "cursor:pointer; font-size:12px; color:{THEME_TEXT_BUTTON}; padding:0 2px;",
                                onmousedown: move |evt: Event<MouseData>| {
                                    evt.stop_propagation();
                                    (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                                        crate::workspace::layout_apply::layout_apply(
                                            &mut st.workspace_layout,
                                            &crate::workspace::layout_apply::op_hide_pane(PaneKind::Toolbar),
                                        );
                                    }));
                                },
                                "\u{00D7}" // ×
                            }
                        }
                    }
                }

                // Toolbar content from YAML — memoized, only re-renders on state changes
                YamlToolbarContent { revision: revision() }

                // Toolbar width is not resizable
            }
            } // close toolbar visibility if

            // ===== Canvas pane (position:absolute) =====
            div {
                style: "position:absolute; left:{ccx}px; top:{ccy}px; width:{ccw}px; height:{cch}px; z-index:{canvas_z}; display:flex; flex-direction:column; overflow:hidden; background-color:{THEME_BG}; border-width:{canvas_border}px; border-style:solid; border-top-color:{THEME_BORDER}; border-right-color:{THEME_BORDER}; border-bottom-color:{THEME_BORDER}; border-left-color:{THEME_BORDER}; box-sizing:border-box;",
                onmousedown: {
                    let act = act.clone();
                    move |_: Event<MouseData>| {
                        open_menu.set(None);
                        panel_menu_sig.set(None);
                        if !canvas_maximized {
                            (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                                crate::workspace::layout_apply::layout_apply(
                                    &mut st.workspace_layout,
                                    &crate::workspace::layout_apply::op_bring_pane_to_front(canvas_pane_id),
                                );
                            }));
                        }
                    }
                },

                // Title bar (hidden when maximized)
                if !canvas_maximized {
                    div {
                        style: "height:20px; min-height:20px; cursor:grab; background-color:{THEME_BG_DARK}; flex-shrink:0; display:flex; align-items:center; padding:0 4px; user-select:none;",
                        onmousedown: move |evt: Event<MouseData>| {
                            evt.stop_propagation();
                            let coords = evt.data().page_coordinates();
                            pane_drag.set(Some((canvas_pane_id, coords.x - cx, coords.y - cy)));
                        },
                        ondoubleclick: {
                            let act = act.clone();
                            let can_maximize = canvas_config.double_click_action == super::workspace::DoubleClickAction::Maximize;
                            move |evt: Event<MouseData>| {
                                if !can_maximize { return; }
                                evt.stop_propagation();
                                pane_drag.set(None);
                                (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                                    crate::workspace::layout_apply::layout_apply(
                                        &mut st.workspace_layout,
                                        &crate::workspace::layout_apply::op_toggle_canvas_maximized(),
                                    );
                                }));
                            }
                        },
                        div { style: "flex:1;" }
                    }
                }

                // Restore button (visible only when maximized)
                if canvas_maximized {
                    button {
                        style: "position:absolute; top:4px; right:4px; z-index:200; background-color:{THEME_BG_DARK}; border-width:1px; border-style:solid; border-top-color:{THEME_BORDER}; border-right-color:{THEME_BORDER}; border-bottom-color:{THEME_BORDER}; border-left-color:{THEME_BORDER}; color:{THEME_TEXT}; cursor:pointer; padding:2px 8px; font-size:10px; border-radius:3px;",
                        title: "Restore canvas (double-click tab bar)",
                        onclick: {
                            let act = act.clone();
                            move |_| {
                                (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                                    crate::workspace::layout_apply::layout_apply(
                                        &mut st.workspace_layout,
                                        &crate::workspace::layout_apply::op_toggle_canvas_maximized(),
                                    );
                                }));
                            }
                        },
                        "⬜ Restore"
                    }
                }

                // Tab bar
                div {
                    style: "display:flex; background-color:{THEME_BG_DARK}; border-bottom-width:1px; border-bottom-style:solid; border-bottom-color:{THEME_BORDER}; padding:2px 4px 0; min-height:28px; align-items:flex-end; flex-shrink:0;",
                    for btn in tab_buttons {
                        {btn}
                    }
                }

                // Canvas
                div {
                    style: "flex:1; position:relative; overflow:hidden;",
                    if has_tabs {
                        canvas {
                            id: "jas-canvas",
                            style: "display:block; width:100%; height:100%; cursor:{canvas_cursor};",
                            // Capture the pointer at the press, so a drag that ends
                            // over the pane's 4 px edge handle (below, on top of the
                            // canvas's edge) still delivers its moves and its release
                            // HERE. Without it a marquee dragged to the window's edge
                            // lost its release (web level 2, jyh/jas #836: 47 scripts).
                            onpointerdown: move |evt: Event<PointerData>| {
                                crate::interpreter::renderer::capture_pointer_on("jas-canvas", evt.data().pointer_id());
                            },
                            onmousedown: on_mousedown,
                            onmousemove: on_mousemove,
                            onmouseup: on_mouseup,
                            ondoubleclick: on_dblclick,
                            onwheel: on_wheel,
                        }
                    } else {
                        span {
                            style: "position:absolute; top:10px; right:12px; width:54px; height:24px; opacity:0.25;",
                            dangerous_inner_html: BRAND_LOGO_SVG,
                        }
                    }
                }

                // Edge resize handles (always present; shared border handles
                // at z-index:100 take priority when they exist)
                div {
                    style: "position:absolute; top:0; left:0; width:4px; height:100%; cursor:ew-resize;",
                    onmousedown: move |evt: Event<MouseData>| {
                        evt.stop_propagation();
                        let coords = evt.data().page_coordinates();
                        pane_resize.set(Some((canvas_pane_id, EdgeSide::Left, coords.x, coords.y, cw, ch, cx, cy)));
                    },
                }
                div {
                    style: "position:absolute; top:0; right:0; width:4px; height:100%; cursor:ew-resize;",
                    onmousedown: move |evt: Event<MouseData>| {
                        evt.stop_propagation();
                        let coords = evt.data().page_coordinates();
                        pane_resize.set(Some((canvas_pane_id, EdgeSide::Right, coords.x, coords.y, cw, ch, cx, cy)));
                    },
                }
            }
            // (canvas pane is always visible, no close button)

            // ===== Left and Bottom anchored docks (WORKSPACE.md §"Anchored
            // Docks by Edge"). Without these, a dock snapped to the left or
            // bottom edge left the floating layer and was drawn nowhere.
            // The rsx! macro refuses a literal `key` (it guards list items
            // against colliding); each loop runs over an Option, so a
            // constant identity is correct and keeps a resize from
            // remounting the dock. Hence a formatted constant.
            for style in left_dock_style {
                div {
                    key: "{edge_dock_left_key}",
                    id: "jas-edge-dock-left",
                    style: "{style}",
                    onmousedown: move |evt: Event<MouseData>| { evt.stop_propagation(); },
                    DockGroupsView { edge: DockEdge::Left }
                }
            }
            for style in bottom_dock_style {
                div {
                    key: "{edge_dock_bottom_key}",
                    id: "jas-edge-dock-bottom",
                    style: "{style}",
                    onmousedown: move |evt: Event<MouseData>| { evt.stop_propagation(); },
                    DockGroupsView { edge: DockEdge::Bottom }
                }
            }

            // ===== Dock pane (position:absolute) =====
            if pane_snapshot.as_ref().is_some_and(|pl| pl.is_pane_visible(PaneKind::Dock)) {
            div {
                style: "position:absolute; left:{dx}px; top:{dy}px; width:{dw}px; height:{dh}px; z-index:{dock_z}; display:flex; flex-direction:column; overflow:hidden; background-color:{THEME_BG}; border-width:1px; border-style:solid; border-top-color:{THEME_BORDER}; border-right-color:{THEME_BORDER}; border-bottom-color:{THEME_BORDER}; border-left-color:{THEME_BORDER}; box-sizing:border-box;",
                onmousedown: {
                    let act = act.clone();
                    move |evt: Event<MouseData>| {
                        evt.stop_propagation();
                        (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                            crate::workspace::layout_apply::layout_apply(
                                &mut st.workspace_layout,
                                &crate::workspace::layout_apply::op_bring_pane_to_front(dock_pane_id),
                            );
                        }));
                    }
                },

                // Title bar with collapse chevron and close button
                div {
                    style: "height:20px; min-height:20px; cursor:grab; background-color:{THEME_BG_DARK}; flex-shrink:0; display:flex; align-items:center; padding:0 4px; user-select:none; border-bottom-width:1px; border-bottom-style:solid; border-bottom-color:{THEME_BORDER};",
                    onmousedown: move |evt: Event<MouseData>| {
                        evt.stop_propagation();
                        let coords = evt.data().page_coordinates();
                        pane_drag.set(Some((dock_pane_id, coords.x - dx, coords.y - dy)));
                    },
                    div { style: "flex:1;" }
                    // Collapse chevron (if collapsed_width is set)
                    if dock_config.collapsed_width.is_some() {
                        {
                            let act = act.clone();
                            // Chevron points the way the dock will move on click:
                            // collapsed → « (click to expand back toward canvas);
                            // expanded → » (click to collapse out to the edge).
                            // Right-dock convention; mirror would need a per-side flip.
                            let chevron = if dock_collapsed { "\u{00AB}" } else { "\u{00BB}" }; // << or >>
                            rsx! {
                                div {
                                    style: "cursor:pointer; font-size:18px; color:{THEME_TEXT_BUTTON}; padding:0 4px; line-height:1;",
                                    title: "Collapse",
                                    onmousedown: move |evt: Event<MouseData>| {
                                        evt.stop_propagation();
                                        (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                                            st.workspace_layout.toggle_dock_collapsed(dock_id);
                                        }));
                                    },
                                    "{chevron}"
                                }
                            }
                        }
                    }
                    // Close button
                    {
                        let act = act.clone();
                        rsx! {
                            div {
                                style: "cursor:pointer; font-size:12px; color:{THEME_TEXT_BUTTON}; padding:0 2px;",
                                onmousedown: move |evt: Event<MouseData>| {
                                    evt.stop_propagation();
                                    (act.borrow_mut())(Box::new(move |st: &mut AppState| {
                                        crate::workspace::layout_apply::layout_apply(
                                            &mut st.workspace_layout,
                                            &crate::workspace::layout_apply::op_hide_pane(PaneKind::Dock),
                                        );
                                    }));
                                },
                                "\u{00D7}" // x
                            }
                        }
                    }
                }

                // Panel groups
                div {
                    style: "flex:1; {dock_scroll_y()}",
                    DockGroupsView { edge: DockEdge::Right }
                }

                // Left edge resize handle
                div {
                    style: "position:absolute; top:0; left:0; width:4px; height:100%; cursor:ew-resize;",
                    onmousedown: move |evt: Event<MouseData>| {
                        evt.stop_propagation();
                        let coords = evt.data().page_coordinates();
                        pane_resize.set(Some((dock_pane_id, EdgeSide::Left, coords.x, coords.y, dw, dh, dx, dy)));
                    },
                }
            }
            } // close dock visibility if

            // ===== Shared border drag handles =====
            for (snap_idx, bx, by, bw, bh, cursor_css) in shared_borders {
                {
                    let is_vert = cursor_css == "col-resize";
                    rsx! {
                        div {
                            key: "border-{snap_idx}",
                            class: "jas-border-handle",
                            style: "position:absolute; left:{bx}px; top:{by}px; width:{bw}px; height:{bh}px; cursor:{cursor_css}; z-index:100;",
                            onmousedown: move |evt: Event<MouseData>| {
                                evt.stop_propagation();
                                let coords = evt.data().page_coordinates();
                                let start = if is_vert { coords.x } else { coords.y };
                                border_drag.set(Some((snap_idx, start)));
                            },
                        }
                    }
                }
            }

            // ===== Snap preview lines =====
            for (i, (sl_x, sl_y, sl_w, sl_h)) in snap_lines.iter().enumerate() {
                div {
                    key: "snap-line-{i}",
                    style: "position:absolute; left:{sl_x}px; top:{sl_y}px; width:{sl_w}px; height:{sl_h}px; background:rgba(50,120,220,0.8); pointer-events:none; z-index:200;",
                }
            }

            // Floating docks (position:absolute in the pane area, row 118)
            FloatingDocksView {}

            // The dock's drop feedback, the one subscriber to the drag signals
            // (row 124): a sibling, so its re-render never touches the dock tree.
            super::dock_panel::DockDropOverlay {}

            } // close pane container div

            // Panel menu overlay (z-index 1100-1101, above floating docks)
            PanelMenuOverlay {}

            // Color Picker dialog removed — now uses YAML dialog system

            // YAML-interpreted dialogs
            crate::interpreter::dialog_view::YamlDialogView { dialog_ctx: yaml_dialog }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bug 29: the double click itself opens the artboard's options, not the
    /// next click on the canvas.
    #[test]
    fn a_double_click_with_the_artboard_tool_opens_its_options_at_once() {
        use crate::tools::tool::ToolKind;
        let mut st = crate::workspace::app_state::AppState::new();
        st.add_tab(crate::workspace::app_state::TabState::new());
        st.set_tool(ToolKind::Artboard);
        let id = st.tabs[0].model.document().artboards[0].id.clone();
        let (dialog, params) = super::double_click_tool(&mut st, 300.0, 300.0).expect("the options");
        assert_eq!((dialog.as_str(), params["artboard_id"].as_str()), ("artboard_options", Some(id.as_str())));
        assert!(super::double_click_tool(&mut st, -900.0, -900.0).is_none(), "not beside the artboard");
    }

    #[test]
    fn yaml_cursor_to_css_translates_semantic_names_to_css_keywords() {
        // Semantic names declared in tool yaml that aren't valid CSS
        // cursor keywords on the web — the browser silently falls
        // back to the platform default if these reach a `cursor:`
        // CSS property unmapped.
        assert_eq!(yaml_cursor_to_css("open_hand"),  "grab");
        assert_eq!(yaml_cursor_to_css("arrow"),      "default");
        assert_eq!(yaml_cursor_to_css("eyedropper"), "crosshair");
        // CSS uses hyphenated `zoom-in` / `zoom-out`; yaml is
        // snake_case throughout.
        assert_eq!(yaml_cursor_to_css("zoom_in"),    "zoom-in");
        assert_eq!(yaml_cursor_to_css("zoom_out"),   "zoom-out");
        // Custom inline-SVG cursors -- check that the prefix is
        // present rather than the full data URL (less brittle if
        // the SVG path / viewBox tunes).
        assert!(yaml_cursor_to_css("hollow_arrow").starts_with("url("));
        assert!(yaml_cursor_to_css("hollow_arrow_plus").starts_with("url("));

        // Already-valid CSS keywords pass through unchanged so the
        // many tools that declare `cursor: crosshair` / `none` /
        // `grabbing` don't regress.
        assert_eq!(yaml_cursor_to_css("crosshair"), "crosshair");
        assert_eq!(yaml_cursor_to_css("none"),      "none");
        assert_eq!(yaml_cursor_to_css("grabbing"),  "grabbing");
        assert_eq!(yaml_cursor_to_css("default"),   "default");
        assert_eq!(yaml_cursor_to_css("move"),      "move");
    }

    /// Parse a `#rrggbb` hex color into (r, g, b). Test-only helper.
    fn hex_rgb(s: &str) -> (i32, i32, i32) {
        let s = s.trim_start_matches('#');
        let r = i32::from_str_radix(&s[0..2], 16).unwrap();
        let g = i32::from_str_radix(&s[2..4], 16).unwrap();
        let b = i32::from_str_radix(&s[4..6], 16).unwrap();
        (r, g, b)
    }

    /// Largest per-channel absolute difference between two `#rrggbb` colors.
    fn max_channel_dist(a: &str, b: &str) -> i32 {
        let (ar, ag, ab) = hex_rgb(a);
        let (br, bg, bb) = hex_rgb(b);
        (ar - br).abs().max((ag - bg).abs()).max((ab - bb).abs())
    }

    /// The menu's pick is a change of the layout: it is saved with it, and the
    /// panels read it at once.
    #[test]
    fn a_picked_appearance_is_saved_with_the_layout_and_read_by_the_panels() {
        let mut st = AppState::new();
        st.workspace_layout.mark_saved();
        st.set_appearance("light_gray");
        assert!(st.workspace_layout.needs_save(), "the pick is saved with the layout");
        let ctx = crate::workspace::dock_panel::panel_body_eval_ctx_for(&st, "stroke_panel_content")
            .expect("the Stroke panel's scope");
        assert_eq!(ctx["theme"]["colors"]["text"], "#1d1d1f", "the panel's words are the light theme's");
    }

    /// Every rule of the stylesheet that states a background states the
    /// theme's, whatever the appearance: a hover written as a dark grey was a
    /// black bar under black words in Light Gray (row 700). The border handle's
    /// translucent accent is the one that is no name of the theme.
    #[test]
    fn a_background_of_the_stylesheet_is_the_themes() {
        let src = include_str!("app.rs");
        let from = src.find("        style { r#\"").expect("the stylesheet");
        let css = &src[from..from + src[from..].find("\"#  }").expect("its end")];
        let mut seen = 0;
        for line in css.lines() {
            let Some((rule, rest)) = line.split_once("{{ ") else { continue };
            for decl in rest.split(';') {
                let Some((prop, value)) = decl.split_once(':') else { continue };
                if !matches!(prop.trim(), "background" | "background-color") { continue }
                seen += 1;
                let value = value.trim();
                assert!(value.starts_with("var(--jas-") || value.starts_with("{THEME_")
                        || value == "transparent"
                        || rule.contains(".jas-border-handle"),
                        "{}: {value}", rule.trim());
            }
        }
        assert_eq!(seen, 8, "the backgrounds of the stylesheet");
        assert!(!css.contains("--jas-button-hover"), "no appearance sets this name");
    }

    /// The web's own tab bar and canvas frame take the theme's colours: they
    /// were two dark greys, a dark line in Light Gray (row 700). Read from the
    /// source, because a component cannot be drawn in a unit test.
    #[test]
    fn the_tab_bar_and_the_canvas_frame_state_no_colour() {
        let src = include_str!("app.rs");
        let app = &src[..src.find("#[cfg(test)]").expect("the tests")];
        let mut themed = 0;
        for line in app.lines().filter(|l| l.contains("border")) {
            themed += usize::from(line.contains("{THEME_BORDER}"));
            assert!(!line.contains("solid #"), "{}", line.trim());
        }
        assert!(themed >= 8, "only {themed} lines with a border of the theme were read");
    }


    // ── CHAINPOLISH: the checked accent ring must be visible in EVERY
    //    bundled appearance ───────────────────────────────────────────────
    //
    // The checked icon_button paints a background lift (button_checked) PLUS a
    // 2px inset ring in the theme ACCENT (App style block). JYH found the lift
    // alone imperceptible: in every appearance button_checked sits within
    // ~30/channel of pane_bg. The remedy leans on the accent, which is far
    // from pane_bg in all three. This pins BOTH halves of that decision —
    // lift-too-subtle, accent-clearly-visible — against the appearance tables
    // the running app actually loads (`appearance_bootstrap_js`), so the pin can
    // never silently drift from what the app paints.
    #[test]
    fn checked_accent_ring_is_visible_in_every_appearance() {
        // (name, pane_bg, button_checked, accent) — mirrors theme.yaml base
        // (dark_gray) + workspace/appearances/{medium,light}_gray.json.
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace loads");
        let bootstrap = appearance_bootstrap_js(&ws);
        let appearances = [
            ("dark_gray",   "#3c3c3c", "#505050", "#4a90d9"),
            ("medium_gray", "#565656", "#686868", "#5a9ee6"),
            ("light_gray",  "#f0f0f0", "#d4d4d8", "#007aff"),
        ];
        for (name, pane_bg, button_checked, accent) in appearances {
            // Tie the pin to the runtime source of truth (generated from workspace.json).
            assert!(bootstrap.contains(pane_bg),
                "{name}: pane_bg {pane_bg} present in the appearance bootstrap");
            assert!(bootstrap.contains(accent),
                "{name}: accent {accent} present in the appearance bootstrap");
            // The background lift is genuinely subtle — this is WHY the ring
            // is needed, not decoration.
            assert!(max_channel_dist(button_checked, pane_bg) <= 40,
                "{name}: button_checked ({button_checked}) is close to pane_bg \
                 ({pane_bg}) — the lift alone can't carry the checked state");
            // The accent ring is unmistakable against the panel in all three.
            assert!(max_channel_dist(accent, pane_bg) >= 100,
                "{name}: accent ({accent}) stands well clear of pane_bg \
                 ({pane_bg}) — the checked ring reads across the room");
        }
    }

    /// Row 747: the app's root is a Tab stop (its keys are the canvas's), and
    /// with no role Chrome read out the whole window for its name. It is a
    /// group with the app's own name, from the spec (`app.yaml`).
    #[test]
    fn the_app_root_is_a_group_named_by_the_spec() {
        let ws = crate::interpreter::workspace::Workspace::load().expect("bundle loads");
        let want = ws.data()["app"]["name"].as_str().expect("app.yaml names the app");
        assert!(!want.is_empty());
        assert_eq!(app_name().as_deref(), Some(want));
        // The root's own div asks for it.
        let src = include_str!("app.rs");
        let root = src.split(concat!("id: \"{APP", "_ROOT_ID}\",")).nth(1).expect("the root's div");
        let head = root.split("onkeydown: on_keydown,").next().expect("its attributes");
        for want in ["tabindex: \"0\",", "role: \"group\",", "\"aria-label\": app_name(),"] {
            assert!(head.contains(want), "the root's div carries `{want}`");
        }
    }

    /// The script names the root by the id the root has, and takes both halves
    /// of a key. What it does is driven in a browser.
    #[test]
    fn keyboard_home_js_names_the_root() {
        assert!(KEYBOARD_HOME_JS.contains(&format!("getElementById('{APP_ROOT_ID}')")));
        assert!(KEYBOARD_HOME_JS.contains("'keydown'") && KEYBOARD_HOME_JS.contains("'keyup'"));
    }

    // ── CHAINPOLISH: input-modality logic drives the focus ring ──────────
    //
    // INPUT_MODALITY_JS installs capture-phase document listeners that stamp
    // data-input-modality on the root: "mouse" on a pointerdown, "keyboard"
    // on a keydown of any NON-modifier key. The focus ring is gated on
    // :root[data-input-modality="keyboard"], so this contract is what keeps
    // the ring off mouse clicks while preserving it for Tab-nav. Capture phase
    // is load-bearing (runs before :focus lands, no one-frame flash) — pinned
    // here so a refactor to bubble phase or :focus-visible trips the test.
    #[test]
    fn input_modality_js_gates_the_focus_ring_by_modality() {
        let js = INPUT_MODALITY_JS;
        assert!(js.contains("'pointerdown'") && js.contains("'mouse'"),
            "a pointerdown sets mouse modality");
        assert!(js.contains("'keydown'") && js.contains("'keyboard'"),
            "a keydown sets keyboard modality");
        assert!(js.contains("data-input-modality"),
            "modality is written to the data-input-modality attribute");
        assert!(js.contains("documentElement"),
            "the attribute lands on the document root the :root selector reads");
        // Capture phase (third arg true) is what makes the ring correct the
        // instant :focus lands — must not regress to bubble phase.
        assert!(js.matches(", true)").count() >= 2,
            "both listeners are registered in the CAPTURE phase");
        // A bare modifier held for a mouse-driven shortcut must NOT flip
        // modality to keyboard (that would flash the ring back on mid-drag).
        for m in ["Control", "Shift", "Alt", "Meta"] {
            assert!(js.contains(m), "{m} is in the modifier-exclusion set");
        }
    }
}

/// A dock column's vertical scroll (row 66 (b)): the right dock and a left
/// edge dock. Path B bodies inside it are planned at
/// `renderer::path_b_avail_w(renderer::scrollbar_px())`.
pub(crate) fn dock_scroll_y() -> &'static str {
    "overflow-y:auto; scrollbar-gutter:stable;"
}

/// Row 66 (b): the dock reserves its scrollbar's gutter at all times, so the
/// Path B width does not depend on whether the panels overflow the column
/// today. Where scrollbars overlay the content the gutter is 0 wide.
#[cfg(test)]
mod dock_scroll_gutter_tests {
    use super::dock_scroll_y;

    #[test]
    fn a_dock_column_reserves_its_scrollbar_gutter() {
        let s = dock_scroll_y();
        let decls: Vec<(&str, &str)> = s.split(';').filter_map(|d| d.split_once(':')).map(|(k, v)| (k.trim(), v.trim())).collect();
        assert!(decls.contains(&("overflow-y", "auto")), "{s}");
        assert!(decls.contains(&("scrollbar-gutter", "stable")), "{s}");
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod app_mount_appearance_tests {
    use super::App;
    use crate::workspace::app_state::take_shown_appearances;
    use dioxus::prelude::VirtualDom;

    /// Row 713: mounting `App` (initial load / reload) must call
    /// `state.show_appearance()` so the page takes the loaded layout's
    /// appearance instead of staying on the bootstrap default.
    #[test]
    fn row713_app_mount_shows_saved_layout_appearance() {
        let _ = take_shown_appearances();
        let mut dom = VirtualDom::new(App);
        dom.rebuild_in_place();
        let shown = take_shown_appearances();
        assert_eq!(
            shown,
            vec!["dark_gray".to_string()],
            "App mount must call state.show_appearance()"
        );
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod wasm_reload_appearance_tests {
    use super::App;
    use crate::workspace::workspace::{WorkspaceLayout, WORKSPACE_LAYOUT_NAME};
    use dioxus::prelude::VirtualDom;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    /// Row 838: with Space down, a window that loses the keys gives the tool back; one that
    /// loses them with no Space down changes nothing.
    #[wasm_bindgen_test]
    fn row838_the_tool_comes_back_when_the_window_loses_the_keys() {
        use crate::tools::tool::ToolKind;
        let mut dom = VirtualDom::new(App);
        dom.rebuild_in_place();
        let app: crate::workspace::app_state::AppHandle = dom.in_scope(dioxus::prelude::ScopeId::APP, dioxus::prelude::consume_context);
        let lose = || { web_sys::window().unwrap().dispatch_event(&web_sys::Event::new("blur").unwrap()).unwrap(); };
        app.borrow_mut().set_tool(ToolKind::Pen);
        lose();
        assert_eq!(app.borrow().active_tool, ToolKind::Pen);
        app.borrow_mut().lend_hand_to_space();
        assert_eq!(app.borrow().active_tool, ToolKind::Hand, "control");
        lose();
        assert_eq!(app.borrow().active_tool, ToolKind::Pen);
    }

    /// Row 713: on reload, `App` runs `appearance_bootstrap_js` (which paints
    /// the workspace default `dark_gray`) and then `state.show_appearance()`
    /// so a saved `"Workspace"` layout with `light_gray` takes effect on the
    /// page immediately. Removing `state.show_appearance()` from `App` leaves
    /// the page stuck on `dark_gray` (`#3c3c3c`).
    #[wasm_bindgen_test]
    fn row713_web_reload_applies_saved_layout_appearance_to_page() {
        let storage = web_sys::window()
            .and_then(|w| w.local_storage().ok()?)
            .expect("localStorage present in browser lane");
        let ws_key = WorkspaceLayout::storage_key_for(WORKSPACE_LAYOUT_NAME);

        let mut layout = WorkspaceLayout::named(WORKSPACE_LAYOUT_NAME);
        layout.appearance = "light_gray".to_string();
        let json = layout.to_json().expect("serialize layout");
        storage.set_item(&ws_key, &json).expect("write layout");

        let _ = js_sys::eval("delete window.activeAppearanceName;");
        let mut dom = VirtualDom::new(App);
        dom.rebuild_in_place();

        let active = js_sys::eval("getActiveAppearance()")
            .ok()
            .and_then(|v| v.as_string())
            .unwrap_or_default();
        let pane_bg = js_sys::eval(
            "document.documentElement.style.getPropertyValue('--jas-pane-bg').trim()",
        )
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_default();

        let _ = storage.remove_item(&ws_key);
        let _ = js_sys::eval("applyAppearance('dark_gray')");

        assert_eq!(
            active, "light_gray",
            "App mount must apply the saved layout's appearance over the bootstrap default"
        );
        assert_eq!(
            pane_bg, "#f0f0f0",
            "App mount must update --jas-pane-bg to the saved layout's appearance"
        );
    }
}
