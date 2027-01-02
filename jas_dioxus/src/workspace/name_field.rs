//! The field over an artboard's name on the canvas, which the Artboard tool's
//! double click on the name opens (TOOLS.md, "The Artboard tool").

use dioxus::prelude::*;

use super::app_state::AppState;
use crate::document::artboard::{name_field_place, NameFieldPlace};
use crate::interpreter::renderer::{dispatch_action, field_text, focus_new_field};

/// The field's element id.
pub(crate) const NAME_FIELD_ID: &str = "jas-artboard-name-field";

/// The field as it stands: the artboard, its name and where the field lies.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct NameField {
    pub(crate) id: String,
    /// The tab it stands in: two drawings may hold artboards of one id.
    pub(crate) tab: usize,
    pub(crate) name: String,
    pub(crate) place: NameFieldPlace,
}

/// The field of the active document; none when no name is being changed, or its
/// artboard is gone.
pub(crate) fn name_field(st: &AppState) -> Option<NameField> {
    let id = st.artboards_renaming_on_canvas()?;
    let model = &st.tab()?.model;
    let (i, ab) = model.document().artboards.iter().enumerate().find(|(_, a)| a.id == id)?;
    let place = name_field_place(i, ab, model.zoom_level, model.view_offset_x, model.view_offset_y);
    Some(NameField { name: ab.name.clone(), place, id, tab: st.active_tab })
}

/// The field is left: `text` becomes the name, or with none given all stays.
/// Nothing when the field was closed already, as Enter closes it before the
/// browser tells it that it lost the keys.
pub(crate) fn leave(st: &mut AppState, id: &str, text: Option<String>) {
    if st.artboards_renaming_on_canvas().as_deref() != Some(id) {
        return;
    }
    let serde_json::Value::Object(params) = serde_json::json!({"artboard_id": id, "new_name": text}) else { return };
    dispatch_action(if text.is_some() { "confirm_artboard_rename" } else { "cancel_artboard_rename" }, &params, st);
}

/// The field as an element. `run` is the app's way to change its state.
pub(crate) fn name_field_view(f: NameField, run: impl Fn(Box<dyn FnOnce(&mut AppState)>) + Clone + 'static) -> Element {
    let NameFieldPlace { left, bottom, width, size } = f.place;
    let (by_key, by_blur) = (run.clone(), run);
    let (id_key, id_blur) = (f.id.clone(), f.id.clone());
    rsx! {
        input {
            key: "{f.tab} {f.id}",
            id: NAME_FIELD_ID,
            r#type: "text",
            "aria-label": "Artboard name",
            style: "position:absolute; left:{left}px; top:{bottom}px; transform:translateY(-100%); width:{width}px; font:{size}px sans-serif; padding:0 2px; margin:0 0 0 -3px; border:1px solid #4a90d9; background:#fff; color:#000; outline:none; box-sizing:content-box;",
            initial_value: "{f.name}",
            onmounted: move |evt: Event<MountedData>| focus_new_field(&evt),
            onmousedown: move |evt: Event<MouseData>| evt.stop_propagation(),
            onkeydown: move |evt: Event<KeyboardData>| {
                evt.stop_propagation();
                let id = id_key.clone();
                match evt.data().key() {
                    Key::Enter => { let text = field_text(NAME_FIELD_ID); by_key(Box::new(move |st| leave(st, &id, Some(text)))) }
                    Key::Escape => by_key(Box::new(move |st| leave(st, &id, None))),
                    _ => {}
                }
            },
            onblur: move |_: Event<FocusData>| {
                let (id, text) = (id_blur.clone(), field_text(NAME_FIELD_ID));
                by_blur(Box::new(move |st| leave(st, &id, Some(text))));
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::app_state::TabState;

    fn open() -> (AppState, String) {
        let mut st = AppState::new();
        st.add_tab(TabState::new());
        let id = st.tabs[0].model.document().artboards[0].id.clone();
        st.panel_view_mut().unwrap().artboards_renaming_on_canvas = Some(id.clone());
        (st, id)
    }

    #[test]
    fn leaving_the_field_names_the_artboard_in_one_step_and_only_once() {
        let (mut st, id) = open();
        assert_eq!(name_field(&st).expect("the field").name, "Artboard 1");
        leave(&mut st, &id, Some(" Cover ".into()));
        assert_eq!(st.tabs[0].model.document().artboards[0].name, "Cover");
        assert!(name_field(&st).is_none(), "and the field is closed");
        // The browser's blur after it.
        leave(&mut st, &id, Some("Other".into()));
        assert_eq!(st.tabs[0].model.document().artboards[0].name, "Cover");
        st.tabs[0].model.undo();
        assert_eq!(st.tabs[0].model.document().artboards[0].name, "Artboard 1");
        assert!(!st.tabs[0].model.can_undo());
    }

    #[test]
    fn escape_and_an_empty_field_leave_the_name() {
        for text in [None, Some("  ".to_string())] {
            let (mut st, id) = open();
            leave(&mut st, &id, text);
            assert_eq!(st.tabs[0].model.document().artboards[0].name, "Artboard 1");
            assert!(name_field(&st).is_none());
            assert!(!st.tabs[0].model.can_undo());
        }
    }

    /// The Artboard tool's double click: on the name the field opens, inside the
    /// artboard its options.
    #[test]
    fn a_double_click_on_the_name_opens_the_field_and_one_inside_the_dialog() {
        let mut st = AppState::new();
        st.add_tab(TabState::new());
        st.active_tool = crate::tools::tool::ToolKind::Artboard;
        let (zoom, ox, oy) = { let m = &st.tabs[0].model; (m.zoom_level, m.view_offset_x, m.view_offset_y) };
        let id = st.tabs[0].model.document().artboards[0].id.clone();
        let mut at = |st: &mut AppState, x: f64, y: f64| crate::workspace::app::double_click_tool(st, x * zoom + ox, y * zoom + oy);
        assert_eq!(at(&mut st, 5.0, 5.0).expect("the dialog").0, "artboard_options");
        assert!(name_field(&st).is_none());
        assert!(at(&mut st, 20.0, -5.0).is_none(), "no dialog from the name");
        assert_eq!(name_field(&st).expect("the field").id, id);
        // Above the name there is only canvas.
        leave(&mut st, &id, None);
        assert!(at(&mut st, 20.0, -20.0).is_none());
        assert!(name_field(&st).is_none());
        // And inside it is the options again, after a name was changed.
        assert_eq!(at(&mut st, 100.0, 60.0).expect("the dialog").0, "artboard_options");
        assert!(name_field(&st).is_none());
    }

    /// As the browser sends it: two presses and releases, then the double click.
    /// Each opens what is under it, whatever the one before it opened.
    #[test]
    fn every_double_click_opens_what_is_under_it() {
        let mut st = AppState::new();
        st.add_tab(TabState::new());
        st.set_tool(crate::tools::tool::ToolKind::Artboard);
        let (zoom, ox, oy) = { let m = &st.tabs[0].model; (m.zoom_level, m.view_offset_x, m.view_offset_y) };
        let boards = st.tabs[0].model.document().artboards.clone();
        let mut at = |st: &mut AppState, x: f64, y: f64| {
            let (x, y) = (x * zoom + ox, y * zoom + oy);
            crate::workspace::app::move_in_tool(st, x, y, false, false, false);
            for _ in 0..2 {
                let facts = st.artboard_tool_facts();
                let tab = &mut st.tabs[0];
                let tool = tab.tools.get_mut(&crate::tools::tool::ToolKind::Artboard).unwrap();
                tool.set_document_facts(&facts);
                tool.on_press(&mut tab.model, x, y, false, false);
                tool.on_release(&mut tab.model, x, y, false, false);
            }
            let dialog = crate::workspace::app::double_click_tool(st, x, y).map(|d| d.0);
            let field = name_field(st).map(|f| f.id);
            if let Some(id) = &field { leave(st, id, None); }
            (dialog, field.is_some())
        };
        let options = Some("artboard_options".to_string());
        for (x, y, want) in [(100.0, 60.0, (options.clone(), false)), (-300.0, 300.0, (None, false)), (20.0, -5.0, (None, true)),
                             (100.0, 60.0, (options.clone(), false)), (-300.0, 300.0, (None, false))] {
            assert_eq!(at(&mut st, x, y), want, "at {x},{y}");
            assert_eq!(st.tabs[0].model.document().artboards, boards, "no button is down: nothing moves");
        }
    }

    #[test]
    fn an_artboard_that_is_gone_has_no_field() {
        let (mut st, _) = open();
        st.panel_view_mut().unwrap().artboards_renaming_on_canvas = Some("gone".into());
        assert!(name_field(&st).is_none());
    }
}
