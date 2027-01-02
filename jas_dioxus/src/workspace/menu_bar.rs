//! Menu bar component.

use std::cell::RefCell;
use std::rc::Rc;

use dioxus::prelude::*;

use super::app_state::{Act, AppHandle, AppState, TabState};
use super::clipboard::{
    clipboard_read_and_paste, clipboard_write, save_active_document,
    open_file_dialog, save_document_as, selection_to_svg,
};
// SaveAsDialog import removed — workspace save-as now uses YAML dialog system
use super::theme::*;
use crate::panels::panel_menu_state::{MenuBarState, PanelMenuState};

#[component]
pub(crate) fn MenuBarView(
    workspace_submenu_open: Signal<bool>,
    appearance_submenu_open: Signal<bool>,
) -> Element {
    let act = use_context::<Act>();
    let app = use_context::<AppHandle>();
    let revision = use_context::<Signal<u64>>();
    let mbs = use_context::<MenuBarState>();
    let mut panel_menu = use_context::<PanelMenuState>();
    let open_menu = mbs.open_menu;
    let mut yaml_dialog_sig = use_context::<crate::interpreter::dialog_view::DialogCtx>().0;

    // --- Menu dispatch ---
    let dispatch = {
        let act = act.clone();
        let app_for_menu = app.clone();
        let revision_for_menu = revision;
        Rc::new(move |cmd: &str| {
            // Row 532: while text is being typed an Edit command is the
            // session's, as its key is (TYPE_TOOL.md).
            if app_for_menu.borrow().is_typing() {
                let (action, took) = (cmd.to_string(), Rc::new(std::cell::Cell::new(false)));
                let out = took.clone();
                (act.0.borrow_mut())(Box::new(move |st: &mut AppState| out.set(st.run_in_text_session(&action))));
                if took.get() { return; }
            }
            match cmd {
                "new" => {
                    (act.0.borrow_mut())(Box::new(|st: &mut AppState| {
                        st.add_tab(TabState::new());
                    }));
                }
                "open" => {
                    open_file_dialog(app_for_menu.clone(), revision_for_menu, yaml_dialog_sig);
                }
                "save" => {
                    (act.0.borrow_mut())(Box::new(|st: &mut AppState| {
                        save_active_document(st);
                    }));
                }
                "close" => {
                    // No menubar.yaml item emits `close` today. Kept routed
                    // through the YAML `close_tab`, as the tab strip's x and
                    // Cmd-W are, so no close path skips the save prompt.
                    let deferred = Rc::new(RefCell::new(Vec::new()));
                    let out = deferred.clone();
                    (act.0.borrow_mut())(Box::new(move |st: &mut AppState| {
                        let idx = st.active_tab;
                        *out.borrow_mut() = crate::interpreter::renderer::request_close_tab(st, idx);
                    }));
                    let mut sig = yaml_dialog_sig;
                    let effects = deferred.borrow().clone();
                    crate::interpreter::renderer::apply_deferred_dialog_effects(
                        &effects, &app_for_menu, &mut sig);
                }
                // Each runs its action's YAML (`doc.op: {op: undo|redo}`;
                // STATUS-jas item 36).
                "undo" | "redo" => {
                    let action: &'static str = if cmd == "redo" { "redo" } else { "undo" };
                    (act.0.borrow_mut())(Box::new(move |st: &mut AppState| {
                        if let Some(tab) = st.tab() {
                            // Recorder: history nav segments an open
                            // gesture case (pre-nav doc is the oracle).
                            crate::recorder::hooks::history_nav(&tab.model);
                        }
                        let _ = crate::interpreter::renderer::dispatch_action(
                            action, &serde_json::Map::new(), st);
                    }));
                }
                "cut" => {
                    // Reference-aware cut (warn-then-orphan). Cut is
                    // copy-to-clipboard + delete, so it can orphan live
                    // instances exactly like delete; gate it identically.
                    // Empty -> cut inline exactly as before (copy + snapshot
                    // + delete, no dialog). Non-empty -> open the confirm
                    // dialog with the orphan count and return WITHOUT
                    // mutating the clipboard or document; the dialog's Cut
                    // button runs copy + snapshot + delete_selection, so
                    // Cancel is a true no-op. Selection is left intact so the
                    // OK action cuts the same elements.
                    let orphan_count: usize = {
                        let st = app_for_menu.borrow();
                        match st.tab() {
                            Some(tab) => {
                                let doc = tab.model.document();
                                let paths: Vec<Vec<usize>> = doc
                                    .selection
                                    .iter()
                                    .map(|es| es.path.clone())
                                    .collect();
                                crate::document::dependency_index::orphaned_references(
                                    doc, &paths,
                                )
                                .len()
                            }
                            None => 0,
                        }
                    };
                    if orphan_count == 0 {
                        (act.0.borrow_mut())(Box::new(|st: &mut AppState| {
                            if st.tab().is_none() { return; }
                            // Copy to the SYSTEM clipboard (the only clipboard —
                            // D4/D5, see `TabState`), then delete.
                            if let Some(svg) = selection_to_svg(st) {
                                clipboard_write(svg);
                            }
                            let Some(tab) = st.tab_mut() else { return; };
                            crate::document::op_apply::journal_delete_selection(
                                &mut tab.model, "cut_selection");
                        }));
                    } else {
                        let st = app_for_menu.borrow();
                        let live_state =
                            crate::workspace::dock_panel::build_live_state_map(&st);
                        drop(st);
                        let mut params = serde_json::Map::new();
                        params.insert(
                            "count".to_string(),
                            serde_json::json!(orphan_count),
                        );
                        let mut sig = yaml_dialog_sig;
                        crate::interpreter::dialog_view::open_dialog(
                            &mut sig,
                            "cut_orphan_confirm",
                            &params,
                            &live_state,
                        );
                    }
                }
                // Its YAML (`doc.copy_selection_to_clipboard`) writes the
                // selection's payload to the SYSTEM clipboard, the only one.
                "copy" => {
                    (act.0.borrow_mut())(Box::new(|st: &mut AppState| {
                        let _ = crate::interpreter::renderer::dispatch_action(
                            "copy", &serde_json::Map::new(), st);
                    }));
                }
                // Each runs its action's YAML (`doc.paste`), which holds the
                // offset and the layer targeting, as the engine's routes do. R2:
                // plain Paste FLATTENS into the active layer; R3: Paste
                // Preserving Layers differs in layer TARGETING only.
                "paste" | "paste_in_place" | "paste_preserving_layers" => {
                    let action: &'static str = match cmd {
                        "paste" => "paste",
                        "paste_in_place" => "paste_in_place",
                        _ => "paste_preserving_layers",
                    };
                    clipboard_read_and_paste(app_for_menu.clone(), revision_for_menu, yaml_dialog_sig, action);
                }
                // The menu's model verbs, as the web keyboard runs them
                // ([`run_model_verb`]): each runs its declared action.
                "select_all" | "unlock_all" | "hide" | "show_all" | "lock"
                | "group" | "ungroup" | "ungroup_all" | "simplify" | "outline_stroke" | "make_instance" => {
                    let action = cmd.to_string();
                    (act.0.borrow_mut())(Box::new(move |st: &mut AppState| {
                        run_model_verb(&action, st);
                    }));
                }
                "tile_panes" => {
                    (act.0.borrow_mut())(Box::new(|st: &mut AppState| {
                        let dock_collapsed = st.workspace_layout.anchored_dock(super::workspace::DockEdge::Right)
                            .is_some_and(|d| d.collapsed);
                        // Resolve the collapsed-dock width override against the
                        // live pane layout, then dispatch through the shared
                        // layout-op runtime (OP_LOG.md §12). `set_canvas_maximized:
                        // false` reproduces the pre-3d-2 `pl.canvas_maximized = false`.
                        let override_pane = if dock_collapsed {
                            st.workspace_layout.pane_layout.as_ref()
                                .and_then(|pl| pl.pane_by_kind(super::workspace::PaneKind::Dock).map(|p| (p.id, 36.0)))
                        } else {
                            None
                        };
                        crate::workspace::layout_apply::layout_apply(
                            &mut st.workspace_layout,
                            &crate::workspace::layout_apply::op_tile_panes(false, override_pane),
                        );
                    }));
                }
                // Window menu: pane visibility
                "toggle_pane_toolbar" => {
                    (act.0.borrow_mut())(Box::new(|st: &mut AppState| {
                        crate::workspace::layout_apply::layout_apply(
                            &mut st.workspace_layout,
                            &crate::workspace::layout_apply::op_toggle_pane(super::workspace::PaneKind::Toolbar),
                        );
                    }));
                }
                "toggle_pane_dock" => {
                    (act.0.borrow_mut())(Box::new(|st: &mut AppState| {
                        crate::workspace::layout_apply::layout_apply(
                            &mut st.workspace_layout,
                            &crate::workspace::layout_apply::op_toggle_pane(super::workspace::PaneKind::Dock),
                        );
                    }));
                }
                // Window menu: panel visibility. All 16 dock panels route
                // through the ONE generic native toggle_panel path
                // (renderer::dispatch_action), keyed by the panel-id string
                // recovered from the cmd (`toggle_panel_<id>` -> `<id>`, the
                // bundle snake_case name, e.g. `magic_wand`, `gradient`,
                // `concepts`). This replaces the 15 legacy per-panel arms; see
                // actions.yaml `toggle_panel` for the behavior contract (show /
                // hide against the dock model; Color also resets its panel-local
                // mode to HSB on reopen, handled inside the native path).
                c if c.starts_with("toggle_panel_") => {
                    let panel_id = c.strip_prefix("toggle_panel_").unwrap_or("").to_string();
                    (act.0.borrow_mut())(Box::new(move |st: &mut AppState| {
                        let mut p = serde_json::Map::new();
                        p.insert("panel".to_string(), serde_json::json!(panel_id));
                        let _ = crate::interpreter::renderer::dispatch_action(
                            "toggle_panel", &p, st);
                    }));
                }
                "workspace_submenu" | "appearance_submenu" => {
                    // Handled by dynamic submenu rendering, not dispatch
                }
                "document_setup" => {
                    let st = app_for_menu.borrow();
                    let live_state = crate::workspace::dock_panel::build_live_state_map(&st);
                    let outer_scope = crate::interpreter::renderer::build_dialog_outer_scope(&st);
                    drop(st);
                    // Signal is Copy; shadow into a local mutable
                    // binding so the &mut required by open_dialog
                    // doesn't make this dispatch closure FnMut.
                    let mut sig = yaml_dialog_sig;
                    // open_dialog_with_outer threads `active_document`
                    // into the init context, so init expressions like
                    // `active_document.document_setup.bleed_top`
                    // resolve to the persisted value rather than the
                    // YAML default.
                    crate::interpreter::dialog_view::open_dialog_with_outer(
                        &mut sig,
                        "document_setup",
                        &serde_json::Map::new(),
                        &live_state,
                        &outer_scope,
                    );
                }
                "print" => {
                    let st = app_for_menu.borrow();
                    let live_state = crate::workspace::dock_panel::build_live_state_map(&st);
                    let outer_scope = crate::interpreter::renderer::build_dialog_outer_scope(&st);
                    drop(st);
                    let mut sig = yaml_dialog_sig;
                    crate::interpreter::dialog_view::open_dialog_with_outer(
                        &mut sig,
                        "print",
                        &serde_json::Map::new(),
                        &live_state,
                        &outer_scope,
                    );
                }
                "export_to_pdf" => {
                    (act.0.borrow_mut())(Box::new(|st: &mut AppState| {
                        if let Some(tab) = st.tabs.get(st.active_tab) {
                            let filename = format!("{}.pdf", filename_stem(&tab.model.filename));
                            crate::workspace::clipboard::export_pdf(tab.model.document(), &st.brush_libraries, filename);
                        }
                    }));
                }
                // Bundle actions with no bespoke handler above — route through
                // the generic action pipeline (all are defined in actions.yaml).
                // These take no params and do not open dialogs today, so the
                // deferred-effect return is intentionally ignored.
                "save_as" => {
                    // Real handler as of council O1.1. This used to sit in the
                    // pass-through list below, which routes to
                    // `dispatch_action` -- and `save_as`'s declared effect is a
                    // bare `- log:`, so File > Save As did nothing at all in
                    // this port while JasSwift implemented it fully.
                    save_document_as(app_for_menu.clone(), revision_for_menu);
                }
                "revert" => {
                    // JasSwift re-reads the file from disk by path. A browser
                    // has no path, so the saved bytes are retained on the tab
                    // (`TabState::saved_svg`) and re-parsed -- JYH's ruling at
                    // council 2026-07-30, chosen over rewinding the journal so
                    // both ports round-trip through SVG identically.
                    (act.0.borrow_mut())(Box::new(move |st: &mut AppState| {
                        if !crate::workspace::clipboard::can_revert(st) {
                            return;
                        }
                        let name = st
                            .tab()
                            .map(|t| t.model.filename.clone())
                            .unwrap_or_default();
                        // Swift raises an NSAlert with Revert / Cancel; the
                        // browser's own confirm is the same contract.
                        let ok = web_sys::window()
                            .and_then(|w| {
                                w.confirm_with_message(&format!(
                                    "Revert to the saved version of \"{name}\"?\n\
                                     All current modifications will be lost."
                                ))
                                .ok()
                            })
                            .unwrap_or(false);
                        // The action runs its YAML (`doc.revert`, row 374),
                        // through the same pipeline as every bundle action.
                        if ok {
                            let _ = crate::interpreter::renderer::dispatch_action(
                                "revert", &serde_json::Map::new(), st);
                        }
                    }));
                }
                "quit" => crate::interpreter::renderer::dispatch_action_and_show_dialogs(
                    "quit", &act.0, &app_for_menu, yaml_dialog_sig),
                "promote_to_concept"
                | "zoom_in" | "zoom_out" | "zoom_to_actual_size"
                | "fit_active_artboard" | "fit_all_artboards" | "fit_in_window" | "fit_selection" => {
                    let action = cmd.to_string();
                    (act.0.borrow_mut())(Box::new(move |st: &mut AppState| {
                        let _ = crate::interpreter::renderer::dispatch_action(
                            &action, &serde_json::Map::new(), st);
                    }));
                }
                _ => {}
            }
        })
    };

    // Menu data projected from the compiled bundle menubar (menubar.yaml) —
    // the single source of truth. Translate each item to the (label, cmd,
    // shortcut) shape the renderer + dispatch below consume; the dynamic
    // Workspace / Appearance submenus map to their sentinel cmds.
    // Each item carries its bundle `enabled_when` / `checked_when` predicate
    // (None for separators / dynamic submenus) so the renderer can evaluate
    // them live against the menu ctx below — the SAME evaluation the cross-app
    // `menu_state` gate pins.
    // (id, label, cmd, shortcut, enabled_when, checked_when). `id` is the
    // menubar.yaml item id, emitted as the DOM id so a menu entry is
    // spec-addressed rather than matched on its text.
    type MenuItem = (String, String, String, String, Option<String>, Option<String>);
    let menus_owned: Vec<(String, Vec<MenuItem>)> =
        super::menu::menu_bar_model()
            .iter()
            .map(|m| {
                let items = m
                    .entries
                    .iter()
                    .map(|e| match e {
                        super::menu::MenuEntry::Separator => {
                            (String::new(), "---".to_string(), String::new(), String::new(), None, None)
                        }
                        super::menu::MenuEntry::DynamicSubmenu { label, kind } => {
                            let cmd = match kind {
                                super::menu::SubmenuKind::Workspace => "workspace_submenu",
                                super::menu::SubmenuKind::Appearance => "appearance_submenu",
                            };
                            (String::new(), strip_mnemonic(label), cmd.to_string(), String::new(), None, None)
                        }
                        super::menu::MenuEntry::Action {
                            id,
                            label,
                            action,
                            params,
                            shortcut,
                            enabled_when,
                            checked_when,
                        } => (
                            id.clone(),
                            strip_mnemonic(label),
                            cmd_for(action, params),
                            shortcut.clone(),
                            enabled_when.clone(),
                            checked_when.clone(),
                        ),
                    })
                    .collect();
                (strip_mnemonic(&m.label), items)
            })
            .collect();
    let menus = &menus_owned;

    // Live menu evaluation context — the exact namespace shape the bundle's
    // enabled_when / checked_when predicates read (and the menu_state gate
    // pins). Built once per render from AppState; Dioxus re-renders reactively,
    // so each item's enable / check reflects the live document + layout.
    let menu_ctx = build_menu_ctx(&app.borrow());

    // Workspace data for dynamic submenu
    let config_snapshot = app.borrow().app_config.clone();
    let active_layout_name = config_snapshot.active_layout.clone();
    let saved_layout_names = config_snapshot.saved_layouts.clone();

    // Pre-build each menu dropdown as a complete VNode
    let menu_nodes: Vec<Result<VNode, RenderError>> = menus.iter().enumerate().map(|(mi, (menu_name, items))| {
        let menu_name_str = menu_name.to_string();
        let menu_name_str2 = menu_name_str.clone();
        let is_open = open_menu() == Some(menu_name_str.clone());
        let dispatch = dispatch.clone();
        let mut open_menu_sig = open_menu;

        // Pre-build item nodes for this menu
        let item_nodes: Vec<Result<VNode, RenderError>> = if is_open {
            items.iter().flat_map(|(item_id, label, cmd, shortcut, enabled_when, checked_when)| {
                if label.as_str() == "---" {
                    vec![rsx! {
                        div {
                            style: "height:1px; background-color:{THEME_BORDER}; margin:4px 8px;",
                        }
                    }]
                } else if cmd.as_str() == "workspace_submenu" {
                    // Dynamic workspace submenu
                    let act_ws = act.clone();
                    let open_menu_ws = open_menu_sig;
                    let active_name = active_layout_name.clone();
                    let has_saved_layout = active_name != super::workspace::WORKSPACE_LAYOUT_NAME;
                    // The listed layouts and their checks: one rule, pinned by
                    // submenu_entries.json (`menu_state::workspace_entries`).
                    let visible_layouts: Vec<(String, bool)> =
                        crate::interpreter::menu_state::workspace_entries(&saved_layout_names, &active_name)
                            .as_array().into_iter().flatten()
                            .map(|e| (e["name"].as_str().unwrap_or_default().to_string(),
                                      e["checked"].as_bool().unwrap_or(false)))
                            .collect();

                    let mut items: Vec<Result<VNode, RenderError>> = Vec::new();

                    // Submenu trigger with nested flyout
                    items.push({
                        let sub_open = workspace_submenu_open();
                        rsx! {
                            div {
                                style: "position:relative;",
                                onmouseenter: move |_| { workspace_submenu_open.set(true); },
                                onmouseleave: move |_| { workspace_submenu_open.set(false); },

                                div {
                                    class: "jas-menu-item",
                                    style: "padding:4px 24px 4px 16px; cursor:pointer; font-size:13px; color:{THEME_TEXT}; display:flex; justify-content:space-between; white-space:nowrap; border-radius:3px; margin:0 4px;",
                                    span { "{label}" }
                                }

                                if sub_open {
                                    div {
                                        style: "position:absolute; left:100%; top:0; background-color:{THEME_BG}; border-width:1px; border-style:solid; border-top-color:{THEME_BORDER}; border-right-color:{THEME_BORDER}; border-bottom-color:{THEME_BORDER}; border-left-color:{THEME_BORDER}; box-shadow:2px 2px 8px rgba(0,0,0,0.4); min-width:180px; z-index:1001; padding:4px 0; border-radius:4px;",
                                        onmouseenter: move |_| { workspace_submenu_open.set(true); },

                                        // List saved layouts with check mark
                                        for (name, is_active) in visible_layouts.clone() {
                                            {
                                                let act = act_ws.clone();
                                                let check = if is_active { "\u{2713} " } else { "    " };
                                                let display = format!("{check}{name}");
                                                let name_clone = name.clone();
                                                let mut open_menu_cl = open_menu_ws;
                                                rsx! {
                                                    div {
                                                        class: "jas-menu-item",
                                                        style: "padding:4px 16px; cursor:pointer; font-size:13px; color:{THEME_TEXT}; white-space:nowrap; border-radius:3px; margin:0 4px;",
                                                        onmousedown: move |evt: Event<MouseData>| {
                                                            evt.stop_propagation();
                                                            let n = name_clone.clone();
                                                            (act.0.borrow_mut())(Box::new(move |st: &mut AppState| {
                                                                st.switch_layout(&n);
                                                            }));
                                                            open_menu_cl.set(None);
                                                            workspace_submenu_open.set(false);
                                                        },
                                                        "{display}"
                                                    }
                                                }
                                            }
                                        }

                                        // Separator
                                        div { style: "height:1px; background-color:{THEME_BORDER}; margin:4px 8px;" }

                                        // Save As...
                                        {
                                            let mut open_menu_cl = open_menu_ws;
                                            let app_save_as = app.clone();
                                            rsx! {
                                                div {
                                                    class: "jas-menu-item",
                                                    style: "padding:4px 16px; cursor:pointer; font-size:13px; color:{THEME_TEXT}; white-space:nowrap; border-radius:3px; margin:0 4px;",
                                                    onmousedown: move |evt: Event<MouseData>| {
                                                        evt.stop_propagation();
                                                        // Open via YAML dialog system
                                                        let st = app_save_as.borrow();
                                                        let live_state = crate::workspace::dock_panel::build_live_state_map(&st);
                                                        let outer_scope = crate::interpreter::renderer::build_dialog_outer_scope(&st);
                                                        drop(st);
                                                        crate::interpreter::dialog_view::open_dialog_with_outer(
                                                            &mut yaml_dialog_sig,
                                                            "workspace_save_as",
                                                            &serde_json::Map::new(),
                                                            &live_state,
                                                            &outer_scope,
                                                        );
                                                        open_menu_cl.set(None);
                                                        workspace_submenu_open.set(false);
                                                    },
                                                    "Save As\u{2026}"
                                                }
                                            }
                                        }

                                        // Separator
                                        div { style: "height:1px; background-color:{THEME_BORDER}; margin:4px 8px;" }

                                        // Reset to Default
                                        {
                                            let act = act_ws.clone();
                                            let mut open_menu_cl = open_menu_ws;
                                            rsx! {
                                                div {
                                                    class: "jas-menu-item",
                                                    style: "padding:4px 16px; cursor:pointer; font-size:13px; color:{THEME_TEXT}; white-space:nowrap; border-radius:3px; margin:0 4px;",
                                                    onmousedown: move |evt: Event<MouseData>| {
                                                        evt.stop_propagation();
                                                        (act.0.borrow_mut())(Box::new(|st: &mut AppState| {
                                                            st.reset_to_default();
                                                        }));
                                                        open_menu_cl.set(None);
                                                        workspace_submenu_open.set(false);
                                                    },
                                                    "Reset to Default"
                                                }
                                            }
                                        }

                                        // Revert to Saved (enabled only when a named layout is selected)
                                        {
                                            let act = act_ws.clone();
                                            let mut open_menu_cl = open_menu_ws;
                                            let disabled_style = if has_saved_layout {
                                                format!("padding:4px 16px; cursor:pointer; font-size:13px; color:{THEME_TEXT}; white-space:nowrap; border-radius:3px; margin:0 4px;")
                                            } else {
                                                format!("padding:4px 16px; cursor:default; font-size:13px; color:{THEME_TEXT_DIM}; white-space:nowrap; border-radius:3px; margin:0 4px;")
                                            };
                                            rsx! {
                                                div {
                                                    class: if has_saved_layout { "jas-menu-item" } else { "" },
                                                    style: "{disabled_style}",
                                                    onmousedown: move |evt: Event<MouseData>| {
                                                        evt.stop_propagation();
                                                        if has_saved_layout {
                                                            (act.0.borrow_mut())(Box::new(|st: &mut AppState| {
                                                                st.revert_to_saved();
                                                            }));
                                                            open_menu_cl.set(None);
                                                            workspace_submenu_open.set(false);
                                                        }
                                                    },
                                                    "Revert to Saved"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    });
                    items
                } else if cmd.as_str() == "appearance_submenu" {
                    // Dynamic appearance submenu
                    let mut open_menu_ap = open_menu_sig;
                    let act_ap = act.0.clone();

                    // Read available appearances from JS and active name from AppState
                    // (falling back to JS getActiveAppearance if set externally).
                    let appearances: Vec<(String, String)> = {
                        let json = js_sys::eval("getAppearanceList()")
                            .ok()
                            .and_then(|v| v.as_string())
                            .unwrap_or_else(|| "[]".to_string());
                        #[derive(serde::Deserialize)]
                        struct AppEntry { name: String, label: String }
                        serde_json::from_str::<Vec<AppEntry>>(&json)
                            .unwrap_or_default()
                            .into_iter()
                            .map(|e| (e.name, e.label))
                            .collect()
                    };
                    let active_appearance = Some(app.borrow().workspace_layout.appearance.clone())
                        .filter(|s| !s.is_empty())
                        .or_else(|| js_sys::eval("getActiveAppearance()").ok().and_then(|v| v.as_string()));
                    // The rows and their checks: one rule, pinned by
                    // submenu_entries.json (`menu_state::appearance_entries`).
                    let appearance_rows: Vec<(String, String, bool)> =
                        crate::interpreter::menu_state::appearance_entries(&appearances, active_appearance.as_deref())
                            .as_array().into_iter().flatten()
                            .map(|e| (e["name"].as_str().unwrap_or_default().to_string(),
                                      e["label"].as_str().unwrap_or_default().to_string(),
                                      e["checked"].as_bool().unwrap_or(false)))
                            .collect();

                    let mut items: Vec<Result<VNode, RenderError>> = Vec::new();
                    items.push({
                        let sub_open = appearance_submenu_open();
                        rsx! {
                            div {
                                style: "position:relative;",
                                onmouseenter: move |_| { appearance_submenu_open.set(true); },
                                onmouseleave: move |_| { appearance_submenu_open.set(false); },

                                div {
                                    class: "jas-menu-item",
                                    style: "padding:4px 24px 4px 16px; cursor:pointer; font-size:13px; color:{THEME_TEXT}; display:flex; justify-content:space-between; white-space:nowrap; border-radius:3px; margin:0 4px;",
                                    span { "{label}" }
                                }

                                if sub_open {
                                    div {
                                        style: "position:absolute; left:100%; top:0; background-color:{THEME_BG}; border-width:1px; border-style:solid; border-top-color:{THEME_BORDER}; border-right-color:{THEME_BORDER}; border-bottom-color:{THEME_BORDER}; border-left-color:{THEME_BORDER}; box-shadow:2px 2px 8px rgba(0,0,0,0.4); min-width:180px; z-index:1001; padding:4px 0; border-radius:4px;",
                                        onmouseenter: move |_| { appearance_submenu_open.set(true); },

                                        for (name, app_label, is_active) in appearance_rows.clone() {
                                            {
                                                let check = if is_active { "\u{2713} " } else { "    " };
                                                let display = format!("{check}{app_label}");
                                                let name_clone = name.clone();
                                                let act_click = act_ap.clone();
                                                rsx! {
                                                    div {
                                                        class: "jas-menu-item",
                                                        style: "padding:4px 16px; cursor:pointer; font-size:13px; color:{THEME_TEXT}; white-space:nowrap; border-radius:3px; margin:0 4px;",
                                                        onmousedown: move |evt: Event<MouseData>| {
                                                            evt.stop_propagation();
                                                            let name_for_state = name_clone.clone();
                                                            (act_click.borrow_mut())(Box::new(move |st: &mut AppState| {
                                                                st.set_appearance(&name_for_state);
                                                            }));
                                                            open_menu_ap.set(None);
                                                            appearance_submenu_open.set(false);
                                                        },
                                                        "{display}"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    });
                    items
                } else {
                    let dispatch = dispatch.clone();
                    let cmd = cmd.to_string();
                    let mut open_menu_sig2 = open_menu_sig;
                    // Evaluate the bundle predicates against the live menu ctx
                    // (replacing the prior hardcoded per-PanelKind checkmark
                    // match + always-enabled items). A non-empty enabled_when
                    // gates the item; an empty/absent one stays enabled. A
                    // checked_when makes the item show a check glyph when true
                    // and a blank-aligned indent when false; items without one
                    // keep the plain indent. Same eval the menu_state gate pins.
                    let enabled = match enabled_when {
                        Some(e) if !e.is_empty() => {
                            crate::interpreter::expr::eval(e, &menu_ctx).to_bool()
                        }
                        _ => true,
                    };
                    let checked: Option<bool> = match checked_when {
                        Some(c) if !c.is_empty() => {
                            Some(crate::interpreter::expr::eval(c, &menu_ctx).to_bool())
                        }
                        _ => None,
                    };
                    let display_label = match checked {
                        Some(true) => format!("\u{2713} {}", label),
                        _ => format!("    {}", label),
                    };
                    let item_class = if enabled { "jas-menu-item" } else { "" };
                    let cursor = if enabled { "pointer" } else { "default" };
                    let text_color = if enabled { THEME_TEXT } else { THEME_TEXT_DIM };
                    let dom_id = item_id.clone();
                    vec![rsx! {
                        div {
                            id: "{dom_id}",
                            class: "{item_class}",
                            style: "padding:4px 24px 4px 8px; cursor:{cursor}; font-size:13px; color:{text_color}; display:flex; justify-content:space-between; white-space:nowrap; border-radius:3px; margin:0 4px;",
                            onmousedown: move |evt: Event<MouseData>| {
                                evt.stop_propagation();
                                // Disabled items are inert (mirrors the Revert-to-Saved
                                // gate above): no dispatch, menu stays open.
                                if enabled {
                                    dispatch(&cmd);
                                    open_menu_sig2.set(None);
                                }
                            },
                            span { "{display_label}" }
                            span {
                                style: "color:{THEME_TEXT_HINT}; margin-left:24px; font-size:12px;",
                                "{shortcut}"
                            }
                        }
                    }]
                }
            }).collect()
        } else {
            Vec::new()
        };

        let bg = if is_open { THEME_BG_ACTIVE } else { "transparent" };
        rsx! {
            div {
                key: "menu-{mi}",
                style: "position:relative; display:inline-block;",
                div {
                    class: "jas-menu-title",
                    style: "padding:3px 8px; cursor:pointer; font-size:13px; color:{THEME_TEXT}; user-select:none; border-radius:3px; background:{bg};",
                    onmousedown: move |evt: Event<MouseData>| {
                        evt.stop_propagation();
                        panel_menu.open.set(None);
                        let name = menu_name_str2.clone();
                        if open_menu() == Some(name.clone()) {
                            open_menu_sig.set(None);
                        } else {
                            open_menu_sig.set(Some(name));
                        }
                    },
                    "{menu_name_str}"
                }
                if is_open {
                    div {
                        style: "position:absolute; top:100%; left:0; background-color:{THEME_BG}; border-width:1px; border-style:solid; border-top-color:{THEME_BORDER}; border-right-color:{THEME_BORDER}; border-bottom-color:{THEME_BORDER}; border-left-color:{THEME_BORDER}; box-shadow:2px 2px 8px rgba(0,0,0,0.4); min-width:200px; z-index:1000; padding:4px 0;",
                        for node in item_nodes {
                            {node}
                        }
                    }
                }
            }
        }
    }).collect();

    rsx! {
        div {
            style: "display:flex; background-color:{THEME_BG}; border-bottom-width:1px; border-bottom-style:solid; border-bottom-color:{THEME_BORDER}; padding:0 4px; min-height:24px; align-items:center; flex-shrink:0; z-index:300;",
            onmousedown: move |evt: Event<MouseData>| {
                evt.stop_propagation();
            },
            span {
                style: "display:inline-block; width:45px; height:20px; flex-shrink:0; margin-right:4px;",
                dangerous_inner_html: BRAND_LOGO_SVG,
            }
            for node in menu_nodes {
                {node}
            }
        }
    }
}

/// Build the menu evaluation context (TESTING_STRATEGY.md chrome seam): the
/// exact namespaces the bundle's `enabled_when` / `checked_when` predicates
/// read. Its shape matches the seeded contexts in
/// `test_fixtures/algorithms/menu_state.json` so the live menu evaluates
/// precisely what the cross-app `menu_state` gate pins. Mirrors the per-app
/// menu ctx built in the other apps (Python `menu.menu._build_menu_ctx`).
///
/// - `state.tab_count`: open tab count.
/// - `active_document.*`: the 7 document predicates (selection, undo/redo,
///   modified, has_filename = filename does NOT start with "Untitled-",
///   active_layer_locked).
/// - `workspace.has_saved_layout`: active layout != the system "Workspace".
/// - `panels.<id>`: panel_on_screen for all 16 Window-menu panel ids.
/// - `panes.<id>`: is_pane_visible for toolbar / dock.
fn build_menu_ctx(st: &AppState) -> serde_json::Value {
    use super::workspace::{PaneKind, PanelKind, WORKSPACE_LAYOUT_NAME};
    use serde_json::Value as J;

    let active_document = match st.tab() {
        Some(tab) => {
            let m = &tab.model;
            let doc = m.document();
            serde_json::json!({
                "has_selection": !doc.selection.is_empty(),
                "selection_count": doc.selection.len(),
                "can_undo": m.edit_history().0,
                "can_redo": m.edit_history().1,
                "is_modified": m.is_modified(),
                "has_filename": m.has_filename(),
                // §15's VISIBLE HALF: `paste` and `paste_in_place` grey out
                // while the active layer is locked, so the refusal the paste
                // body enforces is seen BEFORE the artist presses Cmd+V rather
                // than experienced as a key that does nothing. It reads
                // `Document::active_layer_locked` — the very function the
                // refusal reads — so the menu and the code cannot disagree.
                "active_layer_locked": doc.active_layer_locked(),
                "selection_has_stroke_to_outline": crate::document::controller::Controller::has_stroke_to_outline(doc),
            })
        }
        None => serde_json::json!({
            "has_selection": false,
            "selection_count": 0,
            "can_undo": false,
            "can_redo": false,
            "is_modified": false,
            "has_filename": false,
            // No document: paste is already disabled by `state.tab_count > 0`,
            // and "the active layer of no document" is not locked.
            "active_layer_locked": false,
            "selection_has_stroke_to_outline": false,
        }),
    };

    // Window-menu panel id -> PanelKind (the `panels.*` namespace). All 16
    // dock panels now have a PanelKind, so each check mark tracks live
    // `is_panel_visible` group membership (gradient / concepts included).
    let panel_kinds: [(&str, PanelKind); 16] = [
        ("artboards", PanelKind::Artboards),
        ("layers", PanelKind::Layers),
        ("color", PanelKind::Color),
        ("swatches", PanelKind::Swatches),
        ("brushes", PanelKind::Brushes),
        ("gradient", PanelKind::Gradient),
        ("stroke", PanelKind::Stroke),
        ("properties", PanelKind::Properties),
        ("character", PanelKind::Character),
        ("paragraph", PanelKind::Paragraph),
        ("align", PanelKind::Align),
        ("boolean", PanelKind::Boolean),
        ("magic_wand", PanelKind::MagicWand),
        ("opacity", PanelKind::Opacity),
        ("symbols", PanelKind::Symbols),
        ("concepts", PanelKind::Concepts),
    ];
    let mut panels = serde_json::Map::new();
    for (id, kind) in panel_kinds {
        panels.insert(id.to_string(), J::Bool(st.workspace_layout.panel_on_screen(kind)));
    }

    let mut panes = serde_json::Map::new();
    for (id, kind) in [("toolbar", PaneKind::Toolbar), ("dock", PaneKind::Dock)] {
        let visible = st
            .workspace_layout
            .pane_layout
            .as_ref()
            .is_some_and(|pl| pl.is_pane_visible(kind));
        panes.insert(id.to_string(), J::Bool(visible));
    }

    serde_json::json!({
        "state": { "tab_count": st.tabs.len() },
        "active_document": active_document,
        "workspace": {
            "has_saved_layout": st.app_config.active_layout != WORKSPACE_LAYOUT_NAME,
        },
        "panels": J::Object(panels),
        "panes": J::Object(panes),
    })
}

/// Strip Windows/GTK-style `&` mnemonic markers from a label for display.
/// The bundle labels (e.g. `&File`, `Zoom &In`) mark the accelerator key for
/// frameworks that support mnemonics; the Dioxus menu bar does not, so the
/// marker is removed for display. `&&` is an escaped literal ampersand → `&`.
fn strip_mnemonic(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            if chars.peek() == Some(&'&') {
                out.push('&');
                chars.next();
            }
            // otherwise drop the mnemonic marker
        } else {
            out.push(c);
        }
    }
    out
}

/// Translate a bundle menu `(action, params)` into the legacy command string
/// the menu dispatch + checkmark logic key on. Actions with a bespoke handler
/// keep their historical cmd name; `toggle_pane`/`toggle_panel` fold their
/// param into the per-target cmd; everything else passes through (handled by
/// the generic `dispatch_action` arm).
fn cmd_for(action: &str, params: &serde_json::Map<String, serde_json::Value>) -> String {
    match action {
        "new_document" => "new".to_string(),
        "open_file" => "open".to_string(),
        "open_document_setup" => "document_setup".to_string(),
        "open_print_dialog" => "print".to_string(),
        "hide_selection" => "hide".to_string(),
        "toggle_pane" => format!(
            "toggle_pane_{}",
            params.get("pane").and_then(|v| v.as_str()).unwrap_or("")
        ),
        "toggle_panel" => format!(
            "toggle_panel_{}",
            params.get("panel").and_then(|v| v.as_str()).unwrap_or("")
        ),
        other => other.to_string(),
    }
}

/// Strip a known extension from a filename so we can append a new one
/// (`Untitled.svg` → `Untitled` → `Untitled.pdf`). Falls back to the
/// raw filename when no extension matches; an empty filename returns
/// `"Untitled"`.
fn filename_stem(filename: &str) -> String {
    let trimmed = filename.trim();
    if trimmed.is_empty() {
        return "Untitled".to_string();
    }
    for ext in [".svg", ".pdf", ".jas"] {
        if let Some(stripped) = trimmed.strip_suffix(ext) {
            return stripped.to_string();
        }
    }
    trimmed.to_string()
}

/// Run one of the menu's model verbs on the active tab, as the web menu and
/// the web keyboard both do: each runs its declared action (`doc.op`, or
/// `doc.make_instance`), as the engine's door and the Mac do. `hide` is
/// `hide_selection`'s cmd name. `false` (nothing
/// run) for any other name.
pub(crate) fn run_model_verb(cmd: &str, st: &mut AppState) -> bool {
    match cmd {
        "select_all" | "unlock_all" | "hide" | "show_all" | "lock" | "group" | "ungroup"
        | "ungroup_all" | "simplify" | "outline_stroke" | "make_instance" => {
            let action = if cmd == "hide" { "hide_selection" } else { cmd };
            let _ = crate::interpreter::renderer::dispatch_action(
                action, &serde_json::Map::new(), st);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_on(svg: &str) -> AppState {
        let mut st = AppState::new();
        st.add_tab(TabState::new());
        st.tabs[st.active_tab].model = crate::document::model::Model::new(
            crate::geometry::svg::svg_to_document(svg), None);
        st
    }

    fn selected_paths(st: &AppState) -> Vec<Vec<usize>> {
        let mut p: Vec<Vec<usize>> = st.tabs[st.active_tab].model.document()
            .selection.iter().map(|es| es.path.clone()).collect();
        p.sort();
        p
    }

    /// Select All on the web (menu and Cmd+A) runs its YAML, `doc.op:
    /// {op: select_all}`: every visible, unlocked direct child of a layer, a
    /// group as one object, and selecting is not an undo step.
    #[test]
    fn select_all_runs_its_yaml_and_records_no_undo_step() {
        let mut st = state_on(include_str!("../../../test_fixtures/svg/locked_inheritance.svg"));
        assert!(run_model_verb("select_all", &mut st));
        assert_eq!(selected_paths(&st), vec![vec![1, 2], vec![1, 3]],
                   "the cyan rect and the Mixed Group; nothing locked");
        assert!(!st.tabs[st.active_tab].model.can_undo(), "select_all recorded an undo step");
    }

    /// The `doc.op` verbs the web keyboard reaches (Cmd+2, Cmd+Alt+2, Cmd+3,
    /// Cmd+Alt+3) are each ONE undo step on this route, as the native table
    /// made them with `with_txn`.
    #[test]
    fn the_doc_op_verbs_are_each_one_undo_step_on_the_web_route() {
        let svg = include_str!("../../../test_fixtures/svg/two_rects.svg");
        let locked = |st: &AppState| -> Vec<bool> {
            st.tabs[st.active_tab].model.document().layers[0].children()
                .map(|cs| cs.iter().map(|c| c.locked()).collect()).unwrap_or_default()
        };
        let hidden = |st: &AppState| -> Vec<bool> {
            st.tabs[st.active_tab].model.document().layers[0].children()
                .map(|cs| cs.iter().map(|c| c.visibility() == crate::geometry::element::Visibility::Invisible).collect())
                .unwrap_or_default()
        };
        let mut st = state_on(svg);
        run_model_verb("select_all", &mut st);
        assert!(run_model_verb("lock", &mut st));
        assert_eq!(locked(&st), vec![true, true], "lock");
        st.tab_mut().unwrap().model.undo();
        assert_eq!(locked(&st), vec![false, false], "one undo restores lock");
        run_model_verb("lock", &mut st);
        assert!(run_model_verb("unlock_all", &mut st));
        assert_eq!(locked(&st), vec![false, false], "unlock_all");
        st.tab_mut().unwrap().model.undo();
        assert_eq!(locked(&st), vec![true, true], "one undo restores unlock_all");

        let mut st = state_on(svg);
        run_model_verb("select_all", &mut st);
        assert!(run_model_verb("hide", &mut st));
        assert_eq!(hidden(&st), vec![true, true], "hide is hide_selection");
        st.tab_mut().unwrap().model.undo();
        assert_eq!(hidden(&st), vec![false, false], "one undo restores hide");
        run_model_verb("hide", &mut st);
        assert!(run_model_verb("show_all", &mut st));
        assert_eq!(hidden(&st), vec![false, false], "show_all");
        st.tab_mut().unwrap().model.undo();
        assert_eq!(hidden(&st), vec![true, true], "one undo restores show_all");
    }

    /// Group, Ungroup and Ungroup All run their YAML (`snapshot` + `doc.op`)
    /// from the web menu and Cmd+G / Cmd+Shift+G: each ONE undo step, as the
    /// native table made them with `with_txn`.
    #[test]
    fn the_group_verbs_are_each_one_undo_step_on_the_web_route() {
        let kinds = |st: &AppState| -> Vec<&'static str> {
            st.tabs[st.active_tab].model.document().layers[0].children()
                .map(|cs| cs.iter().map(|c| if c.is_group() { "group" } else { "leaf" }).collect())
                .unwrap_or_default()
        };
        let mut st = state_on(include_str!("../../../test_fixtures/svg/two_rects.svg"));
        run_model_verb("select_all", &mut st);
        assert!(run_model_verb("group", &mut st));
        assert_eq!(kinds(&st), vec!["group"], "group");
        assert_eq!(selected_paths(&st), vec![vec![0, 0]], "the new group is selected");
        assert!(run_model_verb("ungroup", &mut st));
        assert_eq!(kinds(&st), vec!["leaf", "leaf"], "ungroup");
        assert_eq!(selected_paths(&st), vec![vec![0, 0], vec![0, 1]], "its members are selected");
        st.tab_mut().unwrap().model.undo();
        assert_eq!(kinds(&st), vec!["group"], "one undo restores ungroup");
        st.tab_mut().unwrap().model.undo();
        assert_eq!(kinds(&st), vec!["leaf", "leaf"], "one more restores group");

        let mut st = state_on(include_str!("../../../test_fixtures/svg/group_nested.svg"));
        assert!(run_model_verb("ungroup_all", &mut st));
        assert_eq!(kinds(&st), vec!["leaf", "leaf"], "ungroup_all");
        st.tab_mut().unwrap().model.undo();
        assert_eq!(kinds(&st), vec!["group"], "one undo restores ungroup_all");
        assert!(!st.tabs[st.active_tab].model.can_undo(), "ungroup_all was ONE step");
    }

    /// Make Instance runs its YAML (`snapshot` + `doc.make_instance`) from the
    /// web menu: a reference to the one selected element, selected, as ONE
    /// undo step; with two selected it changes nothing.
    #[test]
    fn make_instance_runs_its_yaml_as_one_undo_step() {
        let mut st = state_on(include_str!("../../../test_fixtures/svg/two_rects.svg"));
        let count = |st: &AppState| st.tabs[st.active_tab].model.document().layers[0]
            .children().map_or(0, |c| c.len());
        run_model_verb("select_all", &mut st);
        assert!(run_model_verb("make_instance", &mut st));
        assert_eq!(count(&st), 2, "two selected: nothing");
        assert!(!st.tabs[st.active_tab].model.can_undo(), "and no undo step");
        let model = &mut st.tab_mut().unwrap().model;
        let doc = model.document().clone();
        let mut one = doc.clone();
        one.selection = vec![crate::document::document::ElementSelection::all(vec![0, 0])];
        model.edit_document(one);
        let steps_before = model.can_undo();
        assert!(run_model_verb("make_instance", &mut st));
        assert_eq!(count(&st), 3, "the reference is added");
        assert_eq!(selected_paths(&st), vec![vec![0, 2]], "and selected");
        st.tab_mut().unwrap().model.undo();
        assert_eq!(count(&st), 2, "ONE undo removes it");
        assert_eq!(st.tabs[st.active_tab].model.can_undo(), steps_before, "it was one step");
    }

    /// The web's paste sites hand the clipboard read to `dispatch_action` as
    /// the action's `clipboard` param (`clipboard_read_and_paste`); the YAML's
    /// `doc.paste` lands it: the run stacks, Paste in Place lands at 0 and
    /// stays outside the run, and a failed read pastes nothing.
    #[test]
    fn the_web_paste_dispatch_runs_the_yaml_on_the_clipboard_param() {
        let mut st = state_on(include_str!("../../../test_fixtures/svg/two_rects.svg"));
        let n0 = st.tabs[st.active_tab].model.document().layers[0].children().unwrap().len();
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"><rect x="0" y="0" width="10" height="10"/></svg>"##;
        for action in ["paste", "paste_in_place", "paste"] {
            let mut params = serde_json::Map::new();
            params.insert("clipboard".into(), serde_json::Value::String(svg.into()));
            crate::interpreter::renderer::dispatch_action(action, &params, &mut st);
        }
        let mut params = serde_json::Map::new();
        params.insert("clipboard".into(), serde_json::Value::Null);
        crate::interpreter::renderer::dispatch_action("paste", &params, &mut st);
        let kids = st.tabs[st.active_tab].model.document().layers[0].children().unwrap().to_vec();
        let xs: Vec<f64> = kids[n0..].iter()
            .map(|e| match &**e { crate::geometry::element::Element::Rect(r) => r.x, o => panic!("{o:?}") })
            .collect();
        assert_eq!(xs, vec![24.0, 0.0, 48.0]);
    }

    /// Simplify is an item of the Object menu, works at once with 0.5 pt, and is
    /// one undo step; none when there is nothing to redraw (EDITING.md).
    #[test]
    fn simplify_in_the_object_menu_is_one_step() {
        use crate::geometry::element::Element;
        let round: Vec<String> = (0..40).map(|i| {
            let (y, x) = (i as f64 * std::f64::consts::PI / 20.0).sin_cos();
            format!("{},{}", 100.0 + 50.0 * x, 100.0 + 50.0 * y)
        }).collect();
        let svg = |points: &str| format!(r##"<svg xmlns="http://www.w3.org/2000/svg"><polygon points="{points}" fill="#ff0000"/><rect x="0" y="0" width="9" height="9"/></svg>"##);
        let mut st = state_on(&svg(&round.join(" ")));
        assert!(run_model_verb("select_all", &mut st));
        assert!(run_model_verb("simplify", &mut st));
        let model = &mut st.tabs[st.active_tab].model;
        let kids = model.document().layers[0].children().unwrap().to_vec();
        let Element::Path(p) = &*kids[0] else { panic!("{:?}", kids[0]) };
        assert!(p.d.len() < 12, "{:?}", p.d);
        assert!(matches!(&*kids[1], Element::Rect(_)), "all else stays");
        model.undo();
        assert!(matches!(&*model.document().layers[0].children().unwrap()[0], Element::Polygon(_)) && !model.can_undo());
        // Nothing to redraw: no step.
        let mut st = state_on(&svg("").replace(r##"<polygon points="" fill="#ff0000"/>"##, ""));
        assert!(run_model_verb("select_all", &mut st));
        assert!(run_model_verb("simplify", &mut st));
        assert!(!st.tabs[st.active_tab].model.can_undo());
    }

    /// Outline Stroke of the Object menu outlines what is drawn: a brushed stroke
    /// too, by the brushes of the app's libraries. One step.
    #[test]
    fn outline_stroke_in_the_object_menu_knows_the_brushes() {
        let mut st = state_on(r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1"><path d="M0,0 L80,0" fill="none" stroke="#ff0000" stroke-width="1" jas:stroke-brush="default_brushes/round_10pt"/></svg>"##);
        assert!(run_model_verb("select_all", &mut st));
        assert!(run_model_verb("outline_stroke", &mut st));
        let model = &mut st.tabs[st.active_tab].model;
        let (_, y, _, h) = model.document().layers[0].children().unwrap()[0].geometric_bounds();
        assert!(y < -3.0 && h > 6.0, "as thick as the brush, not as the plain stroke: {y}, {h}");
        model.undo();
        assert!(!model.can_undo());
    }

    /// A text among the operands is left as it is and the notice says so; the
    /// operation is done all the same. A text on top cannot cut.
    #[test]
    fn a_boolean_that_leaves_a_text_opens_the_notice() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"><rect x="0" y="0" width="10" height="10"/><rect x="5" y="0" width="10" height="10"/><text x="0" y="40">hello</text></svg>"##;
        for (action, left, detail) in [
            ("boolean_union", 2, "A text cannot be joined or cut. It was left as it was."),
            ("boolean_subtract_front", 3, "Nothing was changed: a text cannot cut."),
        ] {
            let mut st = state_on(svg);
            assert!(run_model_verb("select_all", &mut st));
            let deferred = crate::interpreter::renderer::dispatch_action(action, &serde_json::Map::new(), &mut st);
            let kids = st.tabs[st.active_tab].model.document().layers[0].children().unwrap().len();
            assert_eq!(kids, left, "{action}");
            let mut dlg = None;
            assert!(crate::interpreter::renderer::apply_deferred_dialog_effects_to(&deferred, &st, &mut dlg), "{action}: {deferred:?}");
            let ds = dlg.expect("the notice opened");
            assert_eq!(ds.id, "boolean_left_out_notice", "{action}");
            assert_eq!(ds.state.get("detail").and_then(|v| v.as_str()), Some(detail), "{action}");
        }
    }

    /// Row 862: the web's paste route returns a deferred `open_refused_notice`
    /// dialog when the clipboard begins as SVG yet is not well-formed XML, and
    /// opens nothing for well-formed (including empty) SVG, locked layers, or
    /// non-SVG text.
    #[test]
    fn the_web_paste_dispatch_opens_refused_notice_on_malformed_svg() {
        let bad = r##"<svg xmlns="http://www.w3.org/2000/svg"><rect x="10" y="10""##;
        for action in ["paste", "paste_in_place", "paste_preserving_layers"] {
            let mut st = state_on(include_str!("../../../test_fixtures/svg/two_rects.svg"));
            let before = st.tabs[st.active_tab].model.generation();
            let mut params = serde_json::Map::new();
            params.insert("clipboard".into(), serde_json::Value::String(bad.into()));
            let deferred = crate::interpreter::renderer::dispatch_action(action, &params, &mut st);
            assert_eq!(st.tabs[st.active_tab].model.generation(), before, "{action}");
            let mut dlg = None;
            assert!(crate::interpreter::renderer::apply_deferred_dialog_effects_to(&deferred, &st, &mut dlg), "{action}");
            let ds = dlg.expect("open_refused_notice opened");
            assert_eq!(ds.id, "open_refused_notice", "{action}");
            assert_eq!(ds.state.get("filename").and_then(|v| v.as_str()), Some("The clipboard"), "{action}");
            assert_eq!(ds.state.get("detail").and_then(|v| v.as_str()), Some("Nothing was pasted."), "{action}");
        }
        // Controls: empty SVG, valid SVG, plain text, empty/null, locked layer stay silent.
        let mut st = state_on(include_str!("../../../test_fixtures/svg/two_rects.svg"));
        for payload in [
            serde_json::Value::Null,
            serde_json::json!(""),
            serde_json::json!("hello"),
            serde_json::json!("<b>not svg</b>"),
            serde_json::json!(r##"<svg xmlns="http://www.w3.org/2000/svg"/>"##),
        ] {
            let mut params = serde_json::Map::new();
            params.insert("clipboard".into(), payload.clone());
            let deferred = crate::interpreter::renderer::dispatch_action("paste", &params, &mut st);
            assert!(deferred.is_empty(), "{payload:?}: {deferred:?}");
        }
    }

    /// Row 532 (TYPE_TOOL.md, Edit commands while typing), the web's reader of
    /// `text_session/edit_commands.json`: the menu's route
    /// (`AppState::run_in_text_session`) and the keyboard's (the tool's own
    /// `on_key_event`) leave the same text and the same Undo and Redo.
    #[test]
    fn an_edit_command_while_typing_is_the_sessions_by_key_and_by_menu() {
        use crate::tools::tool::KeyMods;
        let corpus: serde_json::Value = serde_json::from_str(
            include_str!(concat!("../../../test_fixtures/", "text_session/edit_commands.json"))).unwrap();
        let cases = corpus["cases"].as_array().unwrap();
        assert!(cases.len() >= 14, "the corpus shrank");
        let mut wrong = vec![];
        use crate::tools::tool::ToolKind;
        for (c, kind) in cases.iter()
            .flat_map(|c| [(c, ToolKind::Type), (c, ToolKind::TypeOnPath)]) {
            for door in ["key", "menu"] {
                let mut st = state_on(include_str!("../../../test_fixtures/svg/rect_with_stroke.svg"));
                st.active_tool = kind;
                let run = |st: &mut AppState, f: &mut dyn FnMut(&mut dyn crate::tools::tool::CanvasTool, &mut crate::document::model::Model)| {
                    let kind = st.active_tool;
                    let tab = st.tab_mut().unwrap();
                    f(tab.tools.get_mut(&kind).unwrap().as_mut(), &mut tab.model);
                };
                run(&mut st, &mut |t, m| {
                    t.on_press(m, 500.0, 500.0, false, false);
                    if kind == ToolKind::TypeOnPath { t.on_move(m, 700.0, 500.0, false, false, true); }
                    let x = if kind == ToolKind::TypeOnPath { 700.0 } else { 500.0 };
                    t.on_release(m, x, 500.0, false, false);
                });
                assert!(st.is_typing(), "the click opened a session");
                let typed = |st: &mut AppState, s: &str| for ch in s.chars() {
                    run(st, &mut |t, m| { t.on_key_event(m, &ch.to_string(), KeyMods::default()); });
                };
                typed(&mut st, c["typed"].as_str().unwrap());
                let mut clipboard = String::new();
                for (i, step) in c["steps"].as_array().unwrap().iter().enumerate() {
                    let at = format!("{kind:?} {} by {door}, step {i}", c["name"]);
                    if step["save"] == true { st.tab_mut().unwrap().model.mark_saved(); }
                    if step["reopen"] == true {
                        run(&mut st, &mut |t, m| {
                            t.on_key_event(m, "Escape", KeyMods::default());
                            t.on_press(m, 510.0, 504.0, false, false);
                            t.on_release(m, 510.0, 504.0, false, false);
                            t.on_key_event(m, "Home", KeyMods::default());
                        });
                    }
                    if let Some(s) = step["type"].as_str() { typed(&mut st, s); }
                    if let Some(keys) = step["keys"].as_array() {
                        for k in keys {
                            let ks = k.as_str().unwrap();
                            run(&mut st, &mut |t, m| { t.on_key_event(m, ks, KeyMods::default()); });
                        }
                    }
                    if let Some(action) = step["do"].as_str() {
                        crate::tools::take_copied_text();
                        if action == "paste" {
                            run(&mut st, &mut |t, m| assert!(t.paste_text(m, &clipboard)));
                        } else if door == "menu" {
                            if !st.run_in_text_session(action) { wrong.push(format!("{at}: not the session's")); }
                        } else {
                            let k = crate::workspace::resolve_key::command_chord(action).unwrap();
                            run(&mut st, &mut |t, m| assert!(t.on_key_event(m, &k.key,
                                KeyMods { shift: k.shift, ctrl: true, alt: false, meta: false })));
                        }
                        if let Some(want) = step.get("clipboard") {
                            let got = crate::tools::take_copied_text();
                            if got.as_deref() != want.as_str() { wrong.push(format!("{at}: clipboard {got:?} want {want}")); }
                            if let Some(t) = got { clipboard = t; }
                        }
                    }
                    let doc = st.tab().unwrap().model.document().clone();
                    let text: Vec<String> = doc.layers.iter().flat_map(|l| l.children().unwrap_or(&[]).to_vec())
                        .filter_map(|e| match &*e { crate::geometry::element::Element::Text(t) => Some(t.content()),
                                                   crate::geometry::element::Element::TextPath(t) => Some(t.content()), _ => None }).collect();
                    if text != vec![step["text"].as_str().unwrap().to_string()] { wrong.push(format!("{at}: text {text:?} want {}", step["text"])); }
                    let ctx = build_menu_ctx(&st);
                    for key in ["can_undo", "can_redo"] {
                        if ctx["active_document"][key] != step[key] { wrong.push(format!("{at}: {key} {} want {}", ctx["active_document"][key], step[key])); }
                    }
                }
                // What is not the session's stays the document's.
                // `delete_selection` has a key and no command chord: it would delete a letter.
                for other in ["save", "group", "paste", "select_tool", "nudge_selection", "delete_selection", ""] {
                    assert!(!st.run_in_text_session(other), "{other:?} is not a typing session's");
                }
                let last = c["steps"].as_array().unwrap().last().unwrap()["text"].as_str().unwrap().to_string();
                run(&mut st, &mut |t, _| assert_eq!(t.edit_session_mut().unwrap().content, last, "and none of them touched the text"));
                // The session ends: the commands and the menu's facts are the document's again.
                run(&mut st, &mut |t, m| { t.on_key_event(m, "Escape", KeyMods::default()); });
                assert!(!st.run_in_text_session("undo"), "no session, no session's undo");
                let m = &st.tab().unwrap().model;
                assert_eq!(m.edit_history(), (m.can_undo(), m.can_redo()), "the document's history");
            }
        }
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
        let mut st = state_on(include_str!("../../../test_fixtures/svg/rect_with_stroke.svg"));
        assert!(!st.is_typing() && !st.run_in_text_session("undo"), "no session: the command is the document's");
    }

    /// Row 533 (TYPE_TOOL.md, Other commands while typing), the web's reader of
    /// `text_session/other_commands.json`: a command that is not the typing
    /// session's is an undo step of its own, after the text typed before it, and
    /// typing goes on only while that text is there to type in.
    #[test]
    fn another_command_while_typing_is_its_own_step() {
        use crate::tools::tool::{KeyMods, ToolKind};
        let corpus: serde_json::Value = serde_json::from_str(
            include_str!(concat!("../../../test_fixtures/", "text_session/other_commands.json"))).unwrap();
        let cases = corpus["cases"].as_array().unwrap();
        assert!(cases.len() >= 15, "the corpus shrank");
        let mut wrong = vec![];
        for (c, kind) in cases.iter().flat_map(|c| [(c, ToolKind::Type), (c, ToolKind::TypeOnPath)]) {
            let at = format!("{kind:?} {}", c["name"]);
            let mut st = state_on(include_str!("../../../test_fixtures/svg/rect_with_stroke.svg"));
            st.active_tool = kind;
            let key = |st: &mut AppState, k: &str| {
                let tab = st.tab_mut().unwrap();
                tab.tools.get_mut(&kind).unwrap().on_key_event(&mut tab.model, k, KeyMods::default());
            };
            let read = |st: &AppState| crate::document::document::describe_for_test(st.tab().unwrap().model.document());
            {
                let tab = st.tab_mut().unwrap();
                let (t, m) = (tab.tools.get_mut(&kind).unwrap(), &mut tab.model);
                t.on_press(m, 500.0, 500.0, false, false);
                t.on_move(m, 500.0, 500.0, false, false, true);
                let x = if kind == ToolKind::TypeOnPath { 700.0 } else { 500.0 };
                t.on_move(m, x, 500.0, false, false, true);
                t.on_release(m, x, 500.0, false, false);
            }
            for ch in "abc".chars() { key(&mut st, &ch.to_string()); }
            assert!(st.is_typing(), "{at}: CONTROL, the gesture opened a session");
            for act in c["do"].as_array().unwrap() {
                let mut params = act["params"].as_object().cloned().unwrap_or_default();
                // As `clipboard_read_and_paste`: the session is asked first.
                if let Some(clip) = act.get("clipboard") {
                    if crate::workspace::clipboard::paste_into_session(&mut st, clip.as_str()) { continue; }
                    params.insert("clipboard".into(), clip.clone());
                }
                crate::interpreter::renderer::dispatch_action(act["action"].as_str().unwrap(), &params, &mut st);
            }
            if st.is_typing() != c["goes_on"].as_bool().unwrap() { wrong.push(format!("{at}: typing {} want {}", st.is_typing(), c["goes_on"])); }
            key(&mut st, "d");
            if serde_json::json!(read(&st)) != c["after"] { wrong.push(format!("{at}: after {:?} want {}", read(&st), c["after"])); }
            key(&mut st, "Escape");
            let mut undone = vec![];
            while st.tab().unwrap().model.can_undo() && undone.len() < 9 {
                st.tab_mut().unwrap().model.undo();
                undone.push(read(&st));
            }
            if serde_json::json!(undone) != c["undo"] { wrong.push(format!("{at}: undo {undone:?} want {}", c["undo"])); }
        }
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    }

    #[test]
    fn run_model_verb_refuses_anything_else() {
        let mut st = state_on(include_str!("../../../test_fixtures/svg/two_rects.svg"));
        for other in ["copy", "paste", "delete", "", "Select_all", "hide_selection"] {
            assert!(!run_model_verb(other, &mut st), "{other:?}");
        }
        assert!(selected_paths(&st).is_empty());
    }

    #[test]
    fn filename_stem_strips_known_extensions() {
        assert_eq!(filename_stem("Untitled.svg"), "Untitled");
        assert_eq!(filename_stem("art.pdf"), "art");
        assert_eq!(filename_stem("doc.jas"), "doc");
    }

    #[test]
    fn filename_stem_keeps_unknown_extension() {
        assert_eq!(filename_stem("photo.png"), "photo.png");
    }

    #[test]
    fn filename_stem_empty_yields_untitled() {
        assert_eq!(filename_stem(""), "Untitled");
        assert_eq!(filename_stem("   "), "Untitled");
    }

    /// Every fact of the document that an item of `menubar.yaml` asks for is
    /// built, with a document and without: one left out reads as null, and its
    /// item is grey for ever.
    #[test]
    fn the_menu_builds_every_fact_its_items_ask_for() {
        let bar = crate::interpreter::workspace::Workspace::load().unwrap().data()["menubar"].to_string();
        let asked: std::collections::BTreeSet<&str> = bar.split("active_document.").skip(1)
            .map(|s| s.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap()).collect();
        assert!(asked.len() >= 7, "{asked:?}");
        let mut st = AppState::new();
        st.tabs.clear();
        let without = build_menu_ctx(&st);
        st.tabs.push(TabState::new());
        st.active_tab = 0;
        let with = build_menu_ctx(&st);
        for fact in asked {
            for ctx in [&without, &with] {
                assert!(!ctx["active_document"][fact].is_null(), "active_document.{fact} is not built: {}", ctx["active_document"]);
            }
        }
    }

    #[test]
    fn live_menu_ctx_drives_enabled_and_checked() {
        // Mirror of the Python LiveMenuStateWiringTest idea: seed a live
        // AppState, build the menu ctx, and assert the bundle predicates the
        // renderer now evaluates yield the right enable / check state — the
        // SAME evaluation the cross-app menu_state gate pins.
        use crate::document::document::{Document, ElementSelection};
        use crate::workspace::workspace::PanelKind;

        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        // Seed a 2-element selection (selection_count == 2). build_menu_ctx
        // reads only doc.selection.len(), so placeholder paths suffice.
        let doc = Document {
            selection: vec![
                ElementSelection::all(vec![0, 0]),
                ElementSelection::all(vec![0, 1]),
            ],
            ..Document::default()
        };
        st.tabs[st.active_tab].model.set_document_for_test(doc);

        let ctx = build_menu_ctx(&st);
        let eval = |e: &str| crate::interpreter::expr::eval(e, &ctx).to_bool();

        // enabled_when wiring with 2 selected: group (>= 2) enabled,
        // make_instance (== 1) disabled, copy (has_selection) enabled,
        // tab-gated items (tab_count > 0) enabled.
        assert!(eval("active_document.selection_count >= 2"), "group enabled @ 2 selected");
        assert!(!eval("active_document.selection_count == 1"), "make_instance disabled @ 2 selected");
        assert!(eval("active_document.has_selection"), "copy enabled with a selection");
        assert!(eval("state.tab_count > 0"), "tab-gated items enabled with an open tab");

        // §15's VISIBLE HALF. Lock the ACTIVE layer and nothing else: `paste`
        // and `paste_in_place` must grey out, while `paste_preserving_layers`,
        // which DIVERTS rather than refusing, must stay available. The
        // asymmetry IS the ruling, so it is asserted rather than assumed.
        //
        // WHY THIS ASSERTION HAS TO LIVE HERE AND CANNOT BE THE SHARED GATE:
        // the cross-app `menu_state` corpus SEEDS its context, so it pins how
        // the predicate is EVALUATED and is structurally blind to a port that
        // forgets to BUILD the key. A missing key evaluates to null -> false ->
        // `!false` -> paste stays enabled, which is silently the pre-ruling
        // behaviour. Only a live-ctx assertion catches that; the Swift twin is
        // `liveMenuCtxDrivesEnabledAndChecked`.
        let paste_expr = "state.tab_count > 0 && !active_document.active_layer_locked";
        assert!(eval(paste_expr), "paste enabled while the active layer is open");
        {
            use crate::geometry::element::{CommonProps, Element, LayerElem};
            let mut locked_doc = Document::default();
            locked_doc.layers = vec![Element::Layer(LayerElem {
                children: Vec::new(),
                common: CommonProps { locked: true, ..CommonProps::default() },
                isolated_blending: false,
                knockout_group: false,
                color: None, prints: true,
            })];
            let mut st_locked = AppState::new();
            if st_locked.tabs.is_empty() {
                st_locked.tabs.push(TabState::new());
                st_locked.active_tab = 0;
            }
            st_locked.tabs[st_locked.active_tab]
                .model
                .set_document_for_test(locked_doc);
            let lctx = build_menu_ctx(&st_locked);
            let leval = |e: &str| crate::interpreter::expr::eval(e, &lctx).to_bool();
            assert!(
                !leval(paste_expr),
                "paste must grey out on a locked active layer"
            );
            assert!(
                leval("state.tab_count > 0"),
                "preserving paste DIVERTS rather than refusing, so its own \
                 predicate stays true and unrelated tab-gated items stay enabled"
            );
        }

        // checked_when wiring: panels.<id> must equal live panel_on_screen
        // (what is DRAWN), not mere group membership.
        crate::workspace::layout_apply::layout_apply(
            &mut st.workspace_layout,
            &crate::workspace::layout_apply::op_show_panel(PanelKind::Layers),
        );
        let ctx2 = build_menu_ctx(&st);
        let eval2 = |e: &str| crate::interpreter::expr::eval(e, &ctx2).to_bool();
        assert_eq!(
            eval2("panels.layers"),
            st.workspace_layout.panel_on_screen(PanelKind::Layers),
            "panels.layers checked_when must equal panel_on_screen",
        );
        assert!(eval2("panels.layers"), "Layers checked after op_show_panel");
        // concepts now HAS a PanelKind but is not in the default layout, so it
        // is still unchecked until summoned; gradient likewise.
        assert!(!eval2("panels.concepts"), "concepts unchecked (not in a group)");
        assert!(!eval2("panels.gradient"), "gradient unchecked (not in a group)");
        // Summon concepts via the generic toggle path -> now checked.
        st.workspace_layout.show_panel_in_last_group(PanelKind::Concepts);
        let ctx3 = build_menu_ctx(&st);
        let eval3 = |e: &str| crate::interpreter::expr::eval(e, &ctx3).to_bool();
        assert!(eval3("panels.concepts"), "concepts checked after summon");
    }

    // The bug (JYH live): Window > Gradient did nothing in the Rust app,
    // because gradient/concepts had no PanelKind and no dispatch arm (concepts
    // hit the log-stub). These tests drive the ACTUAL production path —
    // `dispatch_action("toggle_panel", {panel})` — that the collapsed generic
    // menu arm now routes through, for the two panels that were unreachable.
    fn toggle_panel(st: &mut AppState, panel: &str) {
        let mut p = serde_json::Map::new();
        p.insert("panel".to_string(), serde_json::json!(panel));
        let _ = crate::interpreter::renderer::dispatch_action("toggle_panel", &p, st);
    }

    fn seeded_state() -> AppState {
        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        st
    }

    /// Row 111 (STATUS-flask 886; spec `actions.yaml` toggle_panel): when
    /// Window > <panel> leaves the panel ON SCREEN, the web names that panel's
    /// dock GROUP to bring into view; when it hides the panel, it names nothing.
    /// The Default layout keeps Layers as a background tab of a low group,
    /// which is the case a person hit: raised, and below the dock's fold.
    #[test]
    fn toggle_panel_names_the_group_to_bring_into_view_only_when_left_on_screen() {
        use crate::workspace::workspace::PanelKind;
        let mut st = seeded_state();
        let target = |st: &AppState, k: PanelKind| {
            crate::interpreter::renderer::toggle_panel_view_target(&st.workspace_layout, k)
        };
        assert!(!st.workspace_layout.panel_on_screen(PanelKind::Gradient), "the control: gradient starts hidden");
        toggle_panel(&mut st, "gradient");
        let addr = crate::workspace::layout_apply::find_panel(&st.workspace_layout, PanelKind::Gradient)
            .expect("gradient is in a group once shown");
        assert_eq!(target(&st, PanelKind::Gradient),
                   Some(crate::workspace::test_hook::dock_group_dom_id(addr.group.dock_id.0, addr.group.group_idx)),
                   "shown: its GROUP is the one to bring into view");
        toggle_panel(&mut st, "gradient");
        assert_eq!(target(&st, PanelKind::Gradient), None, "hidden: nothing to bring into view");
    }

    #[test]
    fn toggle_panel_gradient_shows_in_last_group_then_hides() {
        use crate::workspace::workspace::PanelKind;
        let mut st = seeded_state();
        let (_, dock) = st.workspace_layout.anchored.first().unwrap();
        let dock_id = dock.id;
        let last = dock.groups.len() - 1;
        assert!(!st.workspace_layout.is_panel_visible(PanelKind::Gradient));

        // First toggle: SHOW -> lands in dock_main's LAST group, activated.
        toggle_panel(&mut st, "gradient");
        assert!(st.workspace_layout.is_panel_visible(PanelKind::Gradient));
        let g = st.workspace_layout.dock(dock_id).unwrap();
        assert!(
            g.groups[last].panels.contains(&PanelKind::Gradient),
            "gradient summoned into the LAST group of dock_main",
        );
        assert_eq!(
            g.groups[last].active,
            g.groups[last].panels.len() - 1,
            "gradient is the active tab",
        );

        // Second toggle: HIDE.
        toggle_panel(&mut st, "gradient");
        assert!(!st.workspace_layout.is_panel_visible(PanelKind::Gradient));
    }

    // COLOR.md §Color modes: the mode is panel-local state, kept for the
    // session; a reopen re-populates the channel values from the active
    // color, never the mode (a color carries no mode). Driven from a
    // non-default mode, so a reset to the HSB default reds.
    #[test]
    fn toggle_panel_color_reopen_keeps_the_mode() {
        use crate::workspace::color_panel_view::ColorMode;
        use crate::workspace::workspace::PanelKind;
        let mut st = seeded_state();
        assert!(st.workspace_layout.panel_on_screen(PanelKind::Color));
        st.color_panel_mode = ColorMode::Cmyk;
        toggle_panel(&mut st, "color");
        assert!(!st.workspace_layout.panel_on_screen(PanelKind::Color));
        toggle_panel(&mut st, "color");
        assert!(st.workspace_layout.panel_on_screen(PanelKind::Color));
        assert_eq!(st.color_panel_mode, ColorMode::Cmyk);
    }

    #[test]
    fn toggle_panel_concepts_shows_then_hides() {
        use crate::workspace::workspace::PanelKind;
        let mut st = seeded_state();
        assert!(!st.workspace_layout.is_panel_visible(PanelKind::Concepts));
        toggle_panel(&mut st, "concepts");
        assert!(st.workspace_layout.is_panel_visible(PanelKind::Concepts));
        toggle_panel(&mut st, "concepts");
        assert!(!st.workspace_layout.is_panel_visible(PanelKind::Concepts));
    }

    #[test]
    fn toggle_off_last_panel_in_group_removes_the_group() {
        use crate::workspace::workspace::PanelKind;
        let mut st = seeded_state();
        let (_, dock) = st.workspace_layout.anchored.first().unwrap();
        let dock_id = dock.id;
        let before = dock.groups.len();
        // Default group 0 opens with [color, swatches, ...] — a TAB STACK, so
        // only Color is drawn. Swatches is a member that is on screen nowhere,
        // and the toggle raises it before it can hide it.
        let members = dock.groups[0].panels.clone();
        assert!(members.len() >= 2 && members[0] == PanelKind::Color && members[1] == PanelKind::Swatches,
                "the fixture's group 0: {members:?}");
        assert!(st.workspace_layout.panel_on_screen(PanelKind::Color));
        assert!(!st.workspace_layout.panel_on_screen(PanelKind::Swatches));
        toggle_panel(&mut st, "swatches"); // raise: Swatches to the front
        assert!(st.workspace_layout.panel_on_screen(PanelKind::Swatches));
        assert!(!st.workspace_layout.panel_on_screen(PanelKind::Color));
        toggle_panel(&mut st, "swatches"); // now drawn, so this hides it
        // The rest of the group (the spec's, row 160): each is raised if it is
        // not drawn, then hidden, until the group is empty.
        for k in members.iter().filter(|k| **k != PanelKind::Swatches) {
            let id = crate::workspace::layout_apply::panel_kind_str(*k);
            if !st.workspace_layout.panel_on_screen(*k) { toggle_panel(&mut st, id); }
            toggle_panel(&mut st, id);
        }
        for k in &members {
            assert!(!st.workspace_layout.is_panel_visible(*k), "{k:?} hidden");
        }
        let after = st.workspace_layout.dock(dock_id).unwrap().groups.len();
        assert_eq!(after, before - 1, "emptied group auto-removed on toggle-off");
    }

    #[test]
    fn strip_mnemonic_removes_markers() {
        assert_eq!(strip_mnemonic("&File"), "File");
        assert_eq!(strip_mnemonic("Zoom &In"), "Zoom In");
        assert_eq!(strip_mnemonic("Save &As..."), "Save As...");
        assert_eq!(strip_mnemonic("Fit A&ll in Window"), "Fit All in Window");
        assert_eq!(strip_mnemonic("Tile"), "Tile");
        assert_eq!(strip_mnemonic("A && B"), "A & B");
    }
}
