//! What the app keeps between two starts, whatever it is kept in (APP.md, "What
//! is kept between visits"; WORKSPACE.md, "Saved workspaces").
//!
//! The web keeps it in the page's local storage and the Windows app in a folder;
//! both are a [`Shelf`] of texts under names. The rules are here, once.

use super::layout_apply::{layout_apply, op_tile_panes};
use super::workspace::{AppConfig, DockEdge, PaneKind, WorkspaceLayout, WORKSPACE_LAYOUT_NAME};

/// A place that keeps texts under names. Writing to one that is full or
/// forbidden does nothing, and work goes on.
pub(crate) trait Shelf {
    fn get(&self, key: &str) -> Option<String>;
    /// False when it could not be kept: a full or forbidden storage.
    fn set(&self, key: &str, text: &str) -> bool;
    fn remove(&self, key: &str);
}

/// The width a collapsed dock is tiled at.
const COLLAPSED_DOCK: f64 = 36.0;

pub(crate) fn load_config(shelf: &dyn Shelf) -> AppConfig {
    shelf.get(AppConfig::STORAGE_KEY).map_or_else(AppConfig::default, |json| AppConfig::from_json(&json))
}

pub(crate) fn store_config(shelf: &dyn Shelf, config: &AppConfig) {
    if let Ok(json) = config.to_json() { shelf.set(AppConfig::STORAGE_KEY, &json); }
}

/// The saved workspace `name`, or `None` when it is not there or cannot be read.
fn load(shelf: &dyn Shelf, name: &str) -> Option<WorkspaceLayout> {
    WorkspaceLayout::try_from_json(&shelf.get(&WorkspaceLayout::storage_key_for(name))?)
}

/// Store the arrangement in use.
pub(crate) fn store_working_copy(shelf: &dyn Shelf, layout: &WorkspaceLayout) {
    if let Ok(json) = layout.to_json() {
        shelf.set(&WorkspaceLayout::storage_key_for(WORKSPACE_LAYOUT_NAME), &json);
    }
}

/// A copy of the saved workspace `name` to work in; the start arrangement when
/// nothing is stored under that name.
fn working_copy_of(shelf: &dyn Shelf, name: &str) -> WorkspaceLayout {
    let mut layout = load(shelf, name).unwrap_or_else(|| WorkspaceLayout::named(name));
    layout.name = WORKSPACE_LAYOUT_NAME.to_string();
    layout
}

/// The arrangement the app starts with: the working copy; else a copy of the
/// active workspace, which is stored as the working copy.
pub(crate) fn start(shelf: &dyn Shelf, config: &AppConfig) -> WorkspaceLayout {
    if let Some(mut layout) = load(shelf, WORKSPACE_LAYOUT_NAME) {
        layout.name = WORKSPACE_LAYOUT_NAME.to_string();
        return layout;
    }
    let layout = working_copy_of(shelf, &config.active_layout);
    store_working_copy(shelf, &layout);
    layout
}

/// Save As…: the working copy under `name`, which becomes the active one. An
/// empty name and `workspace` in any letter case do nothing.
pub(crate) fn save_as(shelf: &dyn Shelf, config: &mut AppConfig, layout: &WorkspaceLayout, name: &str) -> bool {
    let name = name.trim();
    if name.is_empty() || name.eq_ignore_ascii_case(WORKSPACE_LAYOUT_NAME) { return false; }
    let mut saved = layout.clone();
    saved.name = name.to_string();
    if let Ok(json) = saved.to_json() { shelf.set(&saved.storage_key(), &json); }
    config.register_layout(name);
    config.active_layout = name.to_string();
    store_config(shelf, config);
    store_working_copy(shelf, layout);
    true
}

/// Choosing a name: that workspace becomes the working copy and the active one.
pub(crate) fn switch(shelf: &dyn Shelf, config: &mut AppConfig, layout: &mut WorkspaceLayout, name: &str) {
    *layout = working_copy_of(shelf, name);
    config.active_layout = name.to_string();
    store_config(shelf, config);
    store_working_copy(shelf, layout);
}

/// Revert to Saved: the active workspace anew. Nothing while none is active.
pub(crate) fn revert(shelf: &dyn Shelf, config: &AppConfig, layout: &mut WorkspaceLayout) -> bool {
    if !has_saved_layout(config) { return false; }
    *layout = working_copy_of(shelf, &config.active_layout);
    store_working_copy(shelf, layout);
    true
}

/// Reset to Default: the start arrangement, with no workspace active.
pub(crate) fn reset(shelf: &dyn Shelf, config: &mut AppConfig, layout: &mut WorkspaceLayout) {
    *layout = WorkspaceLayout::named(WORKSPACE_LAYOUT_NAME);
    config.active_layout = WORKSPACE_LAYOUT_NAME.to_string();
    store_config(shelf, config);
    store_working_copy(shelf, layout);
}

/// Window > Tile: it ends a maximised canvas and counts a collapsed dock narrow.
pub(crate) fn tile(layout: &mut WorkspaceLayout) {
    let collapsed = layout.anchored_dock(DockEdge::Right).is_some_and(|d| d.collapsed);
    let narrow = collapsed.then(|| layout.pane_layout.as_ref()
        .and_then(|pl| pl.pane_by_kind(PaneKind::Dock)).map(|p| (p.id, COLLAPSED_DOCK))).flatten();
    layout_apply(layout, &op_tile_panes(false, narrow));
}

/// `workspace.has_saved_layout`: a saved workspace is the active one.
pub(crate) fn has_saved_layout(config: &AppConfig) -> bool { config.active_layout != WORKSPACE_LAYOUT_NAME }

/// The saved names, as the Workspace submenu and its Save As… dialog see them.
pub(crate) fn saved_names(config: &AppConfig) -> Vec<String> {
    crate::interpreter::menu_state::workspace_entries(&config.saved_layouts, &config.active_layout)
        .as_array().into_iter().flatten()
        .filter_map(|e| e["name"].as_str().map(str::to_string)).collect()
}

/// `panels.<id>` of the menu: whether each of the sixteen panels is on the
/// screen. The Window menu's check marks read it.
pub(crate) fn panels_on_screen(layout: &WorkspaceLayout) -> serde_json::Value {
    use super::workspace::PanelKind;
    PanelKind::ALL.iter().chain(&[PanelKind::Brushes, PanelKind::Gradient, PanelKind::Concepts])
        .map(|&kind| (super::layout_apply::panel_kind_str(kind).to_string(), layout.panel_on_screen(kind).into()))
        .collect::<serde_json::Map<_, _>>().into()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    /// A shelf in memory.
    #[derive(Default)]
    pub(crate) struct Memory(pub(crate) RefCell<BTreeMap<String, String>>);
    impl Shelf for Memory {
        fn get(&self, key: &str) -> Option<String> { self.0.borrow().get(key).cloned() }
        fn set(&self, key: &str, text: &str) -> bool { self.0.borrow_mut().insert(key.into(), text.into()); true }
        fn remove(&self, key: &str) { self.0.borrow_mut().remove(key); }
    }

    fn panels(l: &WorkspaceLayout) -> usize {
        l.anchored.iter().flat_map(|(_, d)| &d.groups).map(|g| g.panels.len()).sum()
    }

    #[test]
    fn a_workspace_is_saved_left_reverted_and_chosen_again() {
        let shelf = Memory::default();
        let mut config = load_config(&shelf);
        let mut layout = start(&shelf, &config);
        let full = panels(&layout);
        assert!(has_saved_layout(&config), "Default is the active one on the first day");

        let close = |l: &mut WorkspaceLayout| {
            layout_apply(l, &serde_json::json!({"op": "close_panel", "dock_id": 0, "group_idx": 0, "panel_idx": 0}));
        };
        close(&mut layout);
        assert_eq!(panels(&layout), full - 1, "the control: a panel was closed");
        assert!(!save_as(&shelf, &mut config, &layout, "  "));
        assert!(!save_as(&shelf, &mut config, &layout, " WorkSpace "));
        assert!(save_as(&shelf, &mut config, &layout, " Small "));
        assert_eq!((config.active_layout.as_str(), saved_names(&config).as_slice()),
                   ("Small", &["Default".to_string(), "Small".to_string()][..]));

        close(&mut layout);
        assert!(revert(&shelf, &config, &mut layout));
        assert_eq!(panels(&layout), full - 1, "as it was saved, without the later change");

        switch(&shelf, &mut config, &mut layout, "Default");
        assert_eq!((panels(&layout), layout.name.as_str()), (full, "Workspace"));
        switch(&shelf, &mut config, &mut layout, "Small");
        assert_eq!(panels(&layout), full - 1);

        // Another start finds the same.
        let again = load_config(&shelf);
        assert_eq!((again.active_layout.as_str(), panels(&start(&shelf, &again))), ("Small", full - 1));

        reset(&shelf, &mut config, &mut layout);
        assert_eq!((panels(&layout), has_saved_layout(&config)), (full, false));
        assert!(!revert(&shelf, &config, &mut layout), "nothing to return to");
        assert_eq!(saved_names(&config), ["Default", "Small"], "the saved ones stay");
    }

    #[test]
    fn what_cannot_be_read_counts_as_not_there() {
        let shelf = Memory::default();
        shelf.set("jas_app_config", "garbage");
        shelf.set("jas_layout:Workspace", r#"{"version":0}"#);
        let config = load_config(&shelf);
        assert_eq!(config.active_layout, "Default");
        assert_eq!(panels(&start(&shelf, &config)), panels(&WorkspaceLayout::named("x")));
    }
}
