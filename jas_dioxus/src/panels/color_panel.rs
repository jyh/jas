//! Color panel menu definition.

use crate::workspace::app_state::AppState;
use crate::workspace::color_panel_view::ColorMode;
use crate::workspace::workspace::PanelAddr;
use super::panel_menu::PanelMenuItem;

/// Menu items for the Color panel.
pub fn menu_items() -> Vec<PanelMenuItem> {
    // Source of truth is workspace/panels/color.yaml's `menu:` block
    // (review #15); the generic reader builds the items from the bundle.
    // The five mode rows share `action: set_color_panel_mode`, so the
    // builder folds each `params.mode` into the command
    // (`set_color_panel_mode:grayscale`, …) — `mode_from_command` below
    // splits that suffix back off.
    super::panel_menu::menu_items_from_yaml("color_panel_content")
}

/// Recover the `ColorMode` a menu command targets. The mode rows arrive
/// param-folded from the generic builder as `set_color_panel_mode:<value>`.
fn mode_from_command(cmd: &str) -> Option<ColorMode> {
    let value = cmd.strip_prefix("set_color_panel_mode:")?;
    match value {
        "grayscale" => Some(ColorMode::Grayscale),
        "rgb" => Some(ColorMode::Rgb),
        "hsb" => Some(ColorMode::Hsb),
        "cmyk" => Some(ColorMode::Cmyk),
        "web_safe_rgb" => Some(ColorMode::WebSafeRgb),
        _ => None,
    }
}

/// Dispatch a menu command for the Color panel.
pub fn dispatch(cmd: &str, addr: PanelAddr, state: &mut AppState) -> Vec<serde_json::Value> {
    // Mode changes (folded command form from the YAML radio group).
    if let Some(mode) = mode_from_command(cmd) {
        state.color_panel_mode = mode;
        return Vec::new();
    }

    match cmd {
        "close_panel" => crate::workspace::layout_apply::layout_apply(
            &mut state.workspace_layout,
            &crate::workspace::layout_apply::op_close_panel(addr),
        ),
        // Generic YAML dispatch: `invert_active_color` and
        // `complement_active_color` act on the colour the panel shows (the
        // selection's when there is one, else the default paint) and push the
        // result to recent colours as `set_active_color` does.
        "invert_active_color" => {
            if state.edit_fill_in_edit_session("invert") {
                return Vec::new();
            }
            return super::panel_menu::dispatch_yaml_menu("color_panel_content", cmd, addr, state);
        }
        "complement_active_color" => {
            if state.edit_fill_in_edit_session("complement") {
                return Vec::new();
            }
            return super::panel_menu::dispatch_yaml_menu("color_panel_content", cmd, addr, state);
        }
        _ => {}
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::workspace::{DockEdge, GroupAddr, WorkspaceLayout};

    fn test_app_state() -> AppState {
        AppState {
            tabs: vec![],
            active_tab: 0,
            active_tool: crate::tools::tool::ToolKind::Selection,
            prior_tool_for_spacebar: None,
            key_loan: None,
            app_config: crate::workspace::workspace::AppConfig::default(),
            workspace_layout: WorkspaceLayout::default_layout(),
            fill_on_top: true,
            color_panel_mode: ColorMode::Hsb,
            app_default_fill: Some(crate::geometry::element::Fill::new(crate::geometry::element::Color::WHITE)),
            app_default_stroke: Some(crate::geometry::element::Stroke::new(crate::geometry::element::Color::BLACK, 1.0)),
            swatch_libraries: serde_json::json!({}),
            brush_libraries: serde_json::json!({}),
            gradient_libraries: serde_json::json!({}),
            pending_writes: Vec::new(),
            pending_menu: None,
            stroke_panel: crate::workspace::app_state::StrokePanelState::default(),
            gradient_panel: crate::workspace::app_state::GradientPanelState::default(),
            character_panel: crate::workspace::app_state::CharacterPanelState::default(),
            paragraph_panel: crate::workspace::app_state::ParagraphPanelState::default(),
            align_panel: crate::workspace::app_state::AlignPanelState::default(),
            boolean_panel: crate::workspace::app_state::BooleanPanelState::default(),
            opacity_panel: crate::workspace::app_state::OpacityPanelState::default(),
            swatches_panel: crate::workspace::app_state::SwatchesPanelState::default(),
            layers_drag_target: None,
            layers_drag_source: None,
            row_drag: None,
            layers_search_query: String::new(),
            layers_type_filter: std::collections::HashSet::new(),
            layers_filter_dropdown_open: false,
            artboards_reference_point: "center".to_string(),
            artboards_rearrange_dirty: false,
            symbols_selected: None,
            properties_constrain: false,
            concepts_selected: None,
            panel_state: std::collections::HashMap::new(),
            menu_panel: None,
            left_tool_dialog: None,
        }
    }

    // The menu DATA now comes from workspace/panels/color.yaml; these
    // assertions probe item commands via the `PanelMenuItem` accessors
    // rather than naming the `Action/Toggle/Radio` variants (which count
    // against the genericity metric). The mode rows share one YAML action
    // (`set_color_panel_mode`) and the builder folds `params.mode` into
    // each command.
    fn commands(items: &[PanelMenuItem]) -> Vec<&str> {
        items.iter().filter_map(|i| i.command()).collect()
    }

    #[test]
    fn menu_has_all_modes() {
        let items = menu_items();
        let cmds = commands(&items);
        for c in &[
            "set_color_panel_mode:grayscale",
            "set_color_panel_mode:rgb",
            "set_color_panel_mode:hsb",
            "set_color_panel_mode:cmyk",
            "set_color_panel_mode:web_safe_rgb",
        ] {
            assert!(cmds.contains(c), "menu missing mode command {c}");
        }
    }

    #[test]
    fn menu_has_invert_and_complement() {
        let items = menu_items();
        let cmds = commands(&items);
        assert!(cmds.contains(&"invert_active_color"));
        assert!(cmds.contains(&"complement_active_color"));
    }

    #[test]
    fn dispatch_mode_change() {
        let mut state = test_app_state();
        let addr = PanelAddr {
            group: GroupAddr {
                dock_id: state.workspace_layout.anchored_dock(DockEdge::Right).unwrap().id,
                group_idx: 0,
            },
            panel_idx: 0,
        };
        assert_eq!(state.color_panel_mode, ColorMode::Hsb);
        dispatch("set_color_panel_mode:rgb", addr, &mut state);
        assert_eq!(state.color_panel_mode, ColorMode::Rgb);
    }

    #[test]
    fn is_checked_matches_mode() {
        let mut state = test_app_state();
        assert!(crate::panels::panel_is_checked(
            crate::workspace::workspace::PanelKind::Color, "set_color_panel_mode:hsb", &state));
        assert!(!crate::panels::panel_is_checked(
            crate::workspace::workspace::PanelKind::Color, "set_color_panel_mode:rgb", &state));
        state.color_panel_mode = ColorMode::Cmyk;
        assert!(crate::panels::panel_is_checked(
            crate::workspace::workspace::PanelKind::Color, "set_color_panel_mode:cmyk", &state));
        assert!(!crate::panels::panel_is_checked(
            crate::workspace::workspace::PanelKind::Color, "set_color_panel_mode:hsb", &state));
    }

    #[test]
    fn menu_has_close_action() {
        let items = menu_items();
        assert!(commands(&items).contains(&"close_panel"));
    }

    fn fixture(rel: &str) -> String {
        let path = format!("{}/../test_fixtures/{rel}", env!("CARGO_MANIFEST_DIR"));
        std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {path}: {e}"))
            .trim()
            .to_string()
    }

    /// The corpus cases whose LAST action is one of the two Color menu items.
    fn menu_cases() -> Vec<serde_json::Value> {
        let raw = fixture("actions/color_actions.json");
        let all: Vec<serde_json::Value> =
            serde_json::from_str(&raw).expect("parse color_actions.json");
        all.into_iter()
            .filter(|tc| {
                matches!(
                    tc["actions"]
                        .as_array()
                        .and_then(|a| a.last())
                        .and_then(|s| s["action"].as_str()),
                    Some("invert_active_color" | "complement_active_color")
                )
            })
            .collect()
    }

    /// Run a corpus case's setup (every action but the last) on `setup_svg`,
    /// then seed the active tab's document default fill and stroke with a
    /// chromatic decoy (`#123456`) so a native arm that reads the default paint
    /// instead of the selection cannot meet the golden or no-op by coincidence.
    fn setup_menu_case(tc: &serde_json::Value, setup_svg: &str) -> (AppState, String) {
        let mut setup_tc = tc.clone();
        let actions = setup_tc["actions"].as_array_mut().expect("case actions array");
        let last = actions
            .pop()
            .expect("case has at least one action")["action"]
            .as_str()
            .expect("action name")
            .to_string();
        let mut st = crate::recorder::replay::run_action_case(&setup_tc, setup_svg);
        let decoy = crate::geometry::element::Color::from_hex("#123456").unwrap();
        let tab = st.tab_mut().expect("active tab");
        tab.model.default_fill = Some(crate::geometry::element::Fill::new(decoy));
        tab.model.default_stroke = Some(crate::geometry::element::Stroke::new(decoy, 1.0));
        (st, last)
    }

    fn doc_json(st: &AppState) -> String {
        crate::geometry::test_json::document_to_test_json(
            st.tab().expect("active tab").model.document(),
        )
        .trim()
        .to_string()
    }

    fn menu_addr() -> PanelAddr {
        PanelAddr {
            group: GroupAddr {
                dock_id: crate::workspace::workspace::DockId(0),
                group_idx: 0,
            },
            panel_idx: 0,
        }
    }

    // G7: the Color panel menu's Invert and Complement act on the colour the
    // panel shows (the selection's when there is one), matching the YAML
    // actions pinned by `test_fixtures/actions/color_actions.json` and Swift's
    // `ColorMenuSelectionTests`.
    #[test]
    fn the_color_menus_invert_and_complement_act_on_the_selected_colour() {
        let cases = menu_cases();
        assert!(cases.len() >= 3, "the corpus's menu cases: {}", cases.len());
        let addr = menu_addr();
        for tc in &cases {
            let name = tc["name"].as_str().unwrap();
            let setup_svg = fixture(&format!("svg/{}", tc["setup_svg"].as_str().unwrap()));
            let golden = fixture(&format!("actions/{}", tc["expected_json"].as_str().unwrap()));
            let actions = tc["actions"].as_array().unwrap();
            let key = if actions
                .iter()
                .any(|s| s["action"].as_str() == Some("toggle_fill_on_top"))
            {
                "stroke_color"
            } else {
                "fill_color"
            };
            let want = tc["expected_panel_state"][key]
                .as_str()
                .unwrap_or_else(|| panic!("{name}: expected_panel_state.{key}"))
                .to_ascii_lowercase();

            // CONTROL: this setup, finished by the YAML as the corpus runs it,
            // reaches the golden, so a red below is the menu's and not the harness's.
            let (mut yaml_st, last) = setup_menu_case(tc, &setup_svg);
            let before = doc_json(&yaml_st);
            assert_ne!(
                before, golden,
                "CONTROL {name}: the setup alone is already the golden"
            );
            crate::interpreter::renderer::dispatch_action(
                &last,
                &serde_json::Map::new(),
                &mut yaml_st,
            );
            assert_eq!(
                doc_json(&yaml_st),
                golden,
                "CONTROL {name}: the YAML route does not reach the golden in this harness"
            );

            // THE MENU: the same setup, finished by the Color panel menu.
            let (mut st, _) = setup_menu_case(tc, &setup_svg);
            assert!(
                !st.recent_colors()
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(&want)),
                "CONTROL {name}: {want} is already a recent colour"
            );
            dispatch(&last, addr, &mut st);
            assert_eq!(
                doc_json(&st),
                golden,
                "{name}: the menu's {last} left a document that is not {}",
                tc["expected_json"].as_str().unwrap()
            );
            assert_eq!(
                st.recent_colors().first().map(String::as_str),
                Some(want.as_str()),
                "{name}: the recent strip leads with {:?}, not {want}",
                st.recent_colors().first()
            );
        }
    }

    // Complement of an achromatic colour is a silent no-op (actions.yaml):
    // no document change, nothing added to recent colors, no undo step.
    #[test]
    fn the_color_menus_complement_of_a_gray_selection_is_a_silent_no_op() {
        let complement_tc = menu_cases()
            .into_iter()
            .find(|tc| {
                tc["actions"]
                    .as_array()
                    .and_then(|a| a.last())
                    .and_then(|s| s["action"].as_str())
                    == Some("complement_active_color")
            })
            .expect("color_actions.json has a complement_active_color case");
        let muted = fixture(&format!(
            "svg/{}",
            complement_tc["setup_svg"].as_str().unwrap()
        ));
        assert_eq!(
            muted.matches("fill=\"rgb(200,100,50)\"").count(),
            1,
            "the corpus SVG carries its muted fill exactly once"
        );
        let gray = muted.replace("fill=\"rgb(200,100,50)\"", "fill=\"rgb(128,128,128)\"");
        let (mut st, last) = setup_menu_case(&complement_tc, &gray);
        assert_eq!(last, "complement_active_color");
        let before = doc_json(&st);
        assert!(
            before.contains("\"r\":0.501961"),
            "CONTROL: the rectangle's fill is the gray"
        );
        let recent_before = st.recent_colors().to_vec();
        let undo_before = st.tab().expect("active tab").model.can_undo();
        assert!(!undo_before, "CONTROL: setup leaves no undo step");

        dispatch("complement_active_color", menu_addr(), &mut st);

        assert_eq!(
            doc_json(&st),
            before,
            "complementing a gray changed the document"
        );
        assert_eq!(
            st.recent_colors(),
            recent_before.as_slice(),
            "complementing a gray changed the recent strip to {:?}",
            st.recent_colors()
        );
        assert_eq!(
            st.tab().expect("active tab").model.can_undo(),
            undo_before,
            "complementing a gray left an undo step"
        );
    }
}
