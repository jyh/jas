//! The app without a window: one drawing, worked on through the actions of the
//! menus and panels. The random runs of `jas_laws/` use it to ask the app, and
//! not only its core. It adds nothing: every call is one that the app makes.

use crate::document::model::Model;
use crate::panels::panel_menu::panel_content_id;
use crate::workspace::app_state::{AppState, TabState};
use crate::workspace::dock_panel::panel_body_eval_ctx_for;
use serde_json::{Map, Value};

pub struct AppDriver(AppState);

impl AppDriver {
    pub fn new(model: Model) -> Self {
        let mut st = AppState::new();
        if st.tabs.is_empty() {
            st.tabs.push(TabState::new());
            st.active_tab = 0;
        }
        let tab = st.active_tab;
        st.tabs[tab] = TabState::with_model(model);
        st.show_tab(tab);
        AppDriver(st)
    }

    pub fn model(&mut self) -> &mut Model {
        let tab = self.0.active_tab;
        &mut self.0.tabs[tab].model
    }

    /// Marks these rows of the Layers panel, as clicks on them do.
    pub fn mark_rows(&mut self, rows: Vec<Vec<usize>>) {
        if let Some(marked) = self.0.layers_panel_selection_mut() {
            *marked = rows;
        }
    }

    /// What a menu item does, or a button of `panel`.
    pub fn act(&mut self, action: &str, params: &Map<String, Value>, panel: Option<&str>) {
        let scope = panel
            .and_then(|p| panel_body_eval_ctx_for(&self.0, &panel_content_id(p)))
            .and_then(|ctx| ctx.get("panel").cloned());
        // What comes back is left for the window to do: files, dialogs, the clipboard.
        let _ = crate::interpreter::renderer::dispatch_action_in(action, params, scope.as_ref(), &mut self.0);
    }
}
