//! Align panel menu definition.
//!
//! The Align panel spec is in `transcripts/ALIGN.md` and driven
//! by `workspace/panels/align.yaml`. Use Preview Bounds and Reset
//! Panel run their `actions.yaml` entries through `dispatch_yaml_menu`,
//! and Close Align closes the panel. Operation buttons live in the
//! yaml content tree and dispatch to same-named platform effects
//! (align_left, distribute_top, etc.) implemented in renderer.rs.

use crate::workspace::app_state::AppState;
use crate::workspace::workspace::PanelAddr;
use super::panel_menu::PanelMenuItem;

pub fn menu_items() -> Vec<PanelMenuItem> {
    // Source of truth is workspace/panels/align.yaml's `menu:` block
    // (review #15); the generic reader builds the items from the bundle.
    super::panel_menu::menu_items_from_yaml("align_panel_content")
}

pub fn dispatch(cmd: &str, addr: PanelAddr, state: &mut AppState) -> Vec<serde_json::Value> {
    match cmd {
        "close_panel" => crate::workspace::layout_apply::layout_apply(
            &mut state.workspace_layout,
            &crate::workspace::layout_apply::op_close_panel(addr),
        ),
        "toggle_use_preview_bounds" | "reset_align_panel" => {
            return super::panel_menu::dispatch_yaml_menu("align_panel_content", cmd, addr, state);
        }
        _ => {}
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::app_state::{AlignTo, TabState};
    use crate::workspace::workspace::{DockId, GroupAddr};

    fn test_addr() -> PanelAddr {
        PanelAddr {
            group: GroupAddr { dock_id: DockId(0), group_idx: 0 },
            panel_idx: 0,
        }
    }

    fn state_with_one_tab() -> AppState {
        let mut st = AppState::new();
        st.add_tab(TabState::new());
        st
    }

    #[test]
    fn toggle_use_preview_bounds_flips_both_ways_through_the_menu() {
        let addr = test_addr();
        let mut st = state_with_one_tab();
        assert!(!st.align_panel.use_preview_bounds, "Use Preview Bounds starts false");
        dispatch("toggle_use_preview_bounds", addr, &mut st);
        assert!(st.align_panel.use_preview_bounds, "first menu dispatch turns it true");
        dispatch("toggle_use_preview_bounds", addr, &mut st);
        assert!(!st.align_panel.use_preview_bounds, "second menu dispatch turns it back false");
    }

    #[test]
    fn reset_align_panel_clears_all_four_fields_through_the_menu() {
        let addr = test_addr();
        let mut st = state_with_one_tab();
        st.align_panel.align_to = AlignTo::Artboard;
        st.set_align_key(Some(vec![0, 0]));
        assert_eq!(
            st.align_key(),
            Some(vec![0, 0]),
            "positive control: key object is stored on the shown tab before reset",
        );
        st.align_panel.distribute_spacing = 5.0;
        st.align_panel.use_preview_bounds = true;

        dispatch("reset_align_panel", addr, &mut st);

        assert_eq!(st.align_panel.align_to, AlignTo::Selection);
        assert_eq!(st.align_key(), None);
        assert_eq!(st.align_panel.distribute_spacing, 0.0);
        assert!(!st.align_panel.use_preview_bounds);
    }
}
