//! The open documents of an engine, and the one in front (APP.md, "Documents
//! and their tabs").
//!
//! [`JasEngine`]'s own fields are always the FRONT document's, so every door of
//! the engine reads and writes the document a person sees and none of them
//! knows that there are others. A document behind is a [`Parked`]: its model
//! (undo steps, view, isolation), the text Revert returns to, its file, its tool
//! with a started gesture or text, and the panel and tool-option state that
//! belongs to one document. Twins: the web's `AppState::tabs` and JasSwift's
//! `WorkspaceState`.

use serde_json::Value;

use crate::document::model::Model;
use crate::ffi::JasEngine;
use crate::interpreter::schema::{set_key_home, SetKeyHome};
use crate::interpreter::state_store::StateStore;
use crate::interpreter::workspace::Workspace;

type ToolSlot = Option<(usize, Box<dyn crate::tools::tool::CanvasTool>)>;

/// The panel keys that name rows of ONE document: the web keeps them in
/// `TabPanelSelections` and `TabPanelView`, and the Align key object per tab.
const OWN_PANEL_KEYS: &[(&str, &[&str])] = &[
    ("layers_panel_content", &["layers_panel_selection", "collapsed_paths", "renaming_element",
                               "solo_path", "solo_saved"]),
    ("artboards_panel_content", &["artboards_panel_selection", "panel_selection_anchor", "renaming_artboard", "renaming_on_canvas"]),
    ("align_panel_content", &["key_object_path"]),
];

/// The state keys that `state.yaml` declares per document (a tool's options,
/// most of them): those the web keeps on the tab ([`SetKeyHome::Declared`]).
/// The tabs' own two and the panes' are the window's.
fn is_own_state(key: &str) -> bool {
    !key.starts_with('_') && !key.ends_with("_visible")
        && !matches!(key, "active_tab" | "tab_count" | "canvas_maximized" | "dock_collapsed")
        && matches!(set_key_home(key), SetKeyHome::Declared(_))
}

/// What a store holds for one document.
struct OwnState { panels: Vec<(&'static str, &'static str, Value)>, state: Vec<(String, Value)> }

impl OwnState {
    /// A new document's: the plain tool options, and no row chosen.
    fn plain() -> OwnState {
        let Some(ws) = Workspace::load() else { return OwnState { panels: vec![], state: vec![] } };
        OwnState {
            panels: OWN_PANEL_KEYS.iter().flat_map(|(panel, keys)| {
                let plain = ws.panel_state_defaults(panel);
                keys.iter().map(move |k| (*panel, *k, plain.get(*k).cloned().unwrap_or(Value::Null)))
            }).collect(),
            state: ws.state_defaults().into_iter().filter(|(k, _)| is_own_state(k)).collect(),
        }
    }
    fn of(store: &StateStore) -> OwnState {
        let plain = OwnState::plain();
        OwnState {
            panels: plain.panels.into_iter().map(|(p, k, v)| {
                (p, k, if store.has_panel(p) { store.get_panel(p, k).clone() } else { v })
            }).collect(),
            state: plain.state.into_iter().map(|(k, _)| { let v = store.get(&k).clone(); (k, v) }).collect(),
        }
    }
    /// A panel with no scope yet takes its defaults when it gets one.
    fn put(self, store: &mut StateStore) {
        for (panel, key, v) in self.panels { store.set_panel(panel, key, v); }
        for (key, v) in self.state { store.set(&key, v); }
    }
}

/// A document that is open and not in front.
pub(crate) struct Parked {
    model: Model,
    saved_svg: Option<String>,
    path: Option<String>,
    tool: ToolSlot,
    tools_left: crate::ffi_pointer::ToolsLeft,
    own: OwnState,
}

/// The open documents in the order of their tabs. The one in front is `None`:
/// it lives in the engine's own fields.
#[derive(Default)]
pub(crate) struct Tabs { behind: Vec<Option<Parked>>, front: usize, path: Option<String> }

impl Tabs {
    /// An engine starts with one document.
    pub(crate) fn one() -> Tabs { Tabs { behind: vec![None], front: 0, path: None } }
    /// The document in front was replaced by one with no file (a shell's load
    /// at its start); with none open it is the first.
    pub(crate) fn replaced(&mut self) {
        if self.behind.is_empty() { *self = Tabs::one(); }
        self.path = None;
    }
}

/// Whether two paths name one file. Windows does not tell capitals apart, nor
/// its two slashes.
fn same_file(a: &str, b: &str) -> bool {
    let windows = |p: &str| p.get(1..3).is_some_and(|s| s == ":\\" || s == ":/") || p.starts_with("\\\\");
    if windows(a) && windows(b) {
        let plain = |p: &str| p.replace('/', "\\").to_lowercase();
        return plain(a) == plain(b);
    }
    a == b
}

/// Whether a path ends in a name, which the tab can show.
pub(crate) fn names_a_file(path: &str) -> bool { !name_of(path).is_empty() }

/// The file's name, which the tab shows.
pub(crate) fn name_of(path: &str) -> &str { path.rsplit(['/', '\\']).next().unwrap_or(path) }

impl JasEngine {
    pub(crate) fn document_is_open(&self) -> bool { !self.tabs.borrow().behind.is_empty() }

    /// Every open document's name and whether it is modified, and which is in
    /// front (-1 for none): what `workspace.open_documents` publishes.
    pub(crate) fn open_documents(&self) -> crate::panel_scope::OpenDocuments {
        self.open_documents_in(&self.model.borrow())
    }

    /// [`Self::open_documents`] for a caller that holds the front model.
    pub(crate) fn open_documents_in(&self, front: &Model) -> crate::panel_scope::OpenDocuments {
        let tabs = self.tabs.borrow();
        crate::panel_scope::OpenDocuments {
            documents: tabs.behind.iter().map(|d| {
                let m = d.as_ref().map_or(front, |p| &p.model);
                (m.filename.clone(), m.is_modified())
            }).collect(),
            front: if tabs.behind.is_empty() { -1 } else { tabs.front as i64 },
        }
    }

    /// Every open document as a session stores it, and which is in front.
    pub(crate) fn with_open_tabs(&self, f: impl FnOnce(&[crate::workspace::session::OpenTab], usize)) {
        let (front, tabs) = (self.model.borrow(), self.tabs.borrow());
        let open: Vec<_> = tabs.behind.iter().map(|d| {
            let (m, path) = d.as_ref().map_or((&*front, &tabs.path), |p| (&p.model, &p.path));
            crate::workspace::session::OpenTab {
                filename: &m.filename, document: m.document(), modified: m.is_modified(), path: path.as_deref(),
            }
        }).collect();
        f(&open, tabs.front);
    }

    /// The file the document in front was opened from or last saved to.
    pub(crate) fn front_path(&self) -> Option<String> { self.tabs.borrow().path.clone() }

    /// The document in front was saved to `path`: that is its file and its name.
    pub(crate) fn set_front_path(&self, path: &str) {
        self.tabs.borrow_mut().path = Some(path.to_string());
        self.with_model_mut(|m| m.filename = name_of(path).to_string());
    }

    /// Make `next` the engine's own document, and hand back the one that was.
    fn bring(&self, next: Parked) -> Parked {
        self.give_back_lent_tools();
        // What the store holds of this one's rows is its own; the next brings its own.
        self.follow_layers_rows();
        let own = OwnState::of(&self.store.borrow());
        let was = Parked {
            model: self.put_in_front(next.model),
            saved_svg: self.saved_svg.replace(next.saved_svg),
            path: std::mem::replace(&mut self.tabs.borrow_mut().path, next.path),
            tool: std::mem::replace(&mut *self.tool_slot(), next.tool),
            tools_left: self.tools_left.replace(next.tools_left),
            own,
        };
        next.own.put(&mut self.store.borrow_mut());
        *self.rows_remembered.borrow_mut() = None;
        self.follow_layers_rows();
        *self.row_hand.borrow_mut() = None;
        // A row to scroll to is of the document that was.
        *self.row_to_show.borrow_mut() = None;
        self.sync_viewport();
        was
    }

    /// The tool in hand is the app's: the document that came to the front takes
    /// it up, and keeps its own if that is the one (with what it had begun).
    fn settle(&self) {
        let _ = crate::ffi_pointer::sync_tool_to_state(self);
        self.write_tab_state();
    }

    /// The store's copy of the tabs' two keys, which a click on a tab writes
    /// (`set: {active_tab: …}`) and [`Self::adopt_active_tab`] reads.
    pub(crate) fn write_tab_state(&self) {
        let (n, front) = { let t = self.tabs.borrow(); (t.behind.len(), if t.behind.is_empty() { -1 } else { t.front as i64 }) };
        let mut store = self.store.borrow_mut();
        store.set("tab_count", serde_json::json!(n));
        store.set("active_tab", serde_json::json!(front));
    }

    /// Put a new document at the end of the row of tabs, in front.
    pub(crate) fn add_tab(&self, model: Model, saved_svg: Option<String>, path: Option<String>) {
        let was = self.bring(Parked { model, saved_svg, path, tool: None, tools_left: Default::default(), own: OwnState::plain() });
        {
            let mut t = self.tabs.borrow_mut();
            let front = t.front;
            if let Some(slot) = t.behind.get_mut(front) { *slot = Some(was); }
            t.behind.push(None);
            t.front = t.behind.len() - 1;
        }
        self.with_model_mut(|m| m.center_view_on_current_artboard(&[]));
        self.settle();
    }

    /// Drop the empty document an engine starts with, for those of the last
    /// session: no tab is left, and the next [`Self::add_tab`] is the first. Nobody
    /// saw its name, so the next new document has it.
    pub(crate) fn forget_the_first_document(&self) {
        *self.tabs.borrow_mut() = Tabs::default();
        self.with_model(|m| crate::document::model::take_back_untitled(&m.filename));
    }

    /// Bring the document at `index` to the front. `false` when it is there
    /// already, or there is none.
    pub(crate) fn show_tab(&self, index: usize) -> bool {
        let Some(next) = self.tabs.borrow_mut().behind.get_mut(index).and_then(Option::take) else { return false };
        let was = self.bring(next);
        {
            let mut t = self.tabs.borrow_mut();
            let front = t.front;
            t.behind[front] = Some(was);
            t.front = index;
        }
        self.settle();
        true
    }

    /// Close the document at `index` without asking: `remove_tab`'s rule. The
    /// one to its left comes to the front, or the new first; if another was
    /// closed, the one in front stays. The last one can be closed too.
    pub(crate) fn close_tab(&self, index: usize) -> bool {
        let (n, front) = { let t = self.tabs.borrow(); (t.behind.len(), t.front) };
        if index >= n { return false; }
        if index != front {
            let mut t = self.tabs.borrow_mut();
            t.behind.remove(index);
            if index < front { t.front -= 1; }
            drop(t);
            self.write_tab_state();
            return true;
        }
        self.with_model_mut(|m| m.end_typing());
        if n == 1 {
            // Named, so that it takes no `Untitled-N` from the next document.
            let empty = Model::new(Default::default(), Some(String::new()));
            self.bring(Parked { model: empty, saved_svg: None, path: None, tool: None, tools_left: Default::default(), own: OwnState::plain() });
            *self.tabs.borrow_mut() = Tabs::default();
        } else {
            let next = if index > 0 { index - 1 } else { 1 };
            self.show_tab(next);
            let mut t = self.tabs.borrow_mut();
            t.behind.remove(index);
            if index < next { t.front -= 1; }
        }
        self.settle();
        true
    }

    /// After an act: a click on a tab wrote `state.active_tab`, and that document
    /// comes to the front. A value that names no tab is put back.
    pub(crate) fn adopt_active_tab(&self) -> bool {
        let want = self.store.borrow().get("active_tab").as_f64();
        let shown = want.filter(|w| *w >= 0.0).is_some_and(|w| self.show_tab(w as usize));
        if !shown { self.write_tab_state(); }
        shown
    }

    /// Open a file in a tab of its own, in front; one that is open already comes
    /// forward with what was drawn in it since. `None`, and nothing changed, for
    /// a text that is no drawing.
    pub(crate) fn open_file(&self, text: &str, path: &str) -> Option<Opened> {
        let open = {
            let t = self.tabs.borrow();
            (0..t.behind.len()).find(|&i| {
                let of = if i == t.front { t.path.as_deref() } else { t.behind[i].as_ref().and_then(|p| p.path.as_deref()) };
                of.is_some_and(|p| same_file(p, path))
            })
        };
        if let Some(i) = open {
            self.show_tab(i);
            return Some(Opened::AlreadyOpen);
        }
        let doc = crate::geometry::svg::try_open_svg_document(text)?;
        self.add_tab(Model::new(doc, Some(name_of(path).to_string())), Some(text.to_string()), Some(path.to_string()));
        Some(Opened::New)
    }

    /// Bring the next document with unsaved changes to the front, the one in
    /// front first: Save All's walk, whose host saves each one in front.
    pub(crate) fn show_next_modified(&self) -> bool {
        let open = self.open_documents();
        let front = open.front.max(0) as usize;
        if open.documents.get(front).is_some_and(|d| d.1) { return true; }
        open.documents.iter().position(|d| d.1).is_some_and(|i| self.show_tab(i))
    }
}

/// What [`JasEngine::open_file`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Opened { New, AlreadyOpen }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::*;

    const RED: &str = r##"<svg xmlns="http://www.w3.org/2000/svg"><rect x="5" y="5" width="20" height="20" fill="#ff0000"/></svg>"##;
    const BLUE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg"><circle cx="50" cy="50" r="10" fill="#0000ff"/><rect width="9" height="9"/></svg>"##;

    struct E(*mut JasEngine);
    impl Drop for E { fn drop(&mut self) { unsafe { jas_engine_free(self.0) } } }
    fn take(b: JasBytes) -> String {
        if b.ptr.is_null() { return String::new(); }
        let s = unsafe { std::slice::from_raw_parts(b.ptr, b.len) }.to_vec();
        unsafe { jas_free(b) };
        String::from_utf8(s).unwrap()
    }
    impl E {
        fn new() -> E { E(jas_engine_new()) }
        fn open(&self, svg: &str, path: &str) -> u8 {
            unsafe { jas_document_open(self.0, svg.as_ptr(), svg.len(), path.as_ptr(), path.len()) }
        }
        fn act(&self, req: &str) -> Value {
            let r = take(unsafe { jas_dispatch_action(self.0, req.as_ptr(), req.len()) });
            serde_json::from_str(&r).unwrap_or_else(|_| {
                serde_json::json!({"refused": take(unsafe { jas_last_error_json(self.0) })})
            })
        }
        fn path(&self) -> String { take(unsafe { jas_document_path(self.0) }) }
        fn saved_to(&self, path: &str) -> u8 { unsafe { jas_document_saved_to(self.0, path.as_ptr(), path.len()) } }
        fn engine(&self) -> &JasEngine { unsafe { self.0.as_ref() }.unwrap() }
        /// The row of tabs as the bar draws it, and which is in front.
        fn tabs(&self) -> (Vec<String>, i64) {
            let o = self.engine().open_documents();
            (o.documents.into_iter().map(|(n, m)| if m { format!("{n} *") } else { n }).collect(), o.front)
        }
        fn shapes(&self) -> usize {
            self.engine().with_document(|d| d.layers.iter().map(|l| l.children().map_or(0, |c| c.len())).sum())
        }
        /// A click on the tab at `index`, or on its ×, by the path the plan gives it.
        fn press(&self, id: &str) -> Value {
            let pane = "canvas_pane";
            let plan: Value = serde_json::from_str(&take(unsafe {
                jas_panel_plan(self.0, pane.as_ptr(), pane.len(), 1600, 900) })).unwrap();
            let at = ["chrome", "containers", "leaves"].iter().flat_map(|k| plan[*k].as_array().into_iter().flatten())
                .find(|x| x["id"] == id).unwrap_or_else(|| panic!("{id} is drawn"))["path"].clone();
            let ev = serde_json::json!({"widget": "", "event": "click", "path": at}).to_string();
            let r = take(unsafe { jas_panel_behavior(self.0, pane.as_ptr(), pane.len(), ev.as_ptr(), ev.len()) });
            serde_json::from_str(&r).unwrap_or_else(|_| serde_json::json!({"refused": take(unsafe { jas_last_error_json(self.0) })}))
        }
        fn drag(&self, x: f64) {
            use crate::ffi_pointer::{jas_pointer_event, KIND_MOVE, KIND_PRESS, KIND_RELEASE};
            for (kind, dx) in [(KIND_PRESS, 0.0), (KIND_MOVE, 30.0), (KIND_MOVE, 60.0), (KIND_RELEASE, 60.0)] {
                unsafe { jas_pointer_event(self.0, kind, x + dx, 300.0 + dx, 0) };
            }
        }
        fn empty_engine() -> E { let e = E::new(); assert_eq!(unsafe { jas_document_close(e.0, 0) }, 1); e }
    }

    /// Opening a file leaves the drawing that is open as it is, with its undo
    /// steps and its selection. Until 2027-01 it replaced it, changes and all.
    #[test]
    fn a_file_opens_beside_the_drawing_that_is_open() {
        let _c = crate::ffi_instr::test_lock::lock();
        let e = E::empty_engine();
        assert_eq!(e.open(RED, "C:\\art\\red.svg"), 1);
        e.act(r#"{"menu_item":"menu_select_all"}"#);
        e.act(r#"{"action":"duplicate_selection"}"#);
        e.act(r#"{"action":"delete_selection"}"#);
        let was = e.shapes();
        assert_eq!(e.tabs(), (vec!["red.svg *".to_string()], 0), "CONTROL: it is changed");
        assert_eq!(e.open(BLUE, "C:\\art\\blue.svg"), 1);
        assert_eq!(e.tabs(), (vec!["red.svg *".to_string(), "blue.svg".to_string()], 1));
        assert_eq!(e.shapes(), 2, "the new one is in front");
        assert!(!e.engine().with_model(|m| m.can_undo()), "with nothing to undo");
        let reply = e.press("canvas_tab_0");
        assert_eq!(reply["doc_changed"], true, "the shell repaints: {reply}");
        assert_eq!((e.tabs().1, e.shapes()), (0, was), "a click on its tab brings the first back as it was");
        assert!(e.act(r#"{"menu_item":"menu_undo"}"#)["doc_changed"] == true && e.shapes() > was, "and its undo steps");
        assert_eq!(e.open("<svg><rect", "C:\\art\\broken.svg"), 0, "no drawing, no tab");
        assert_eq!(e.tabs().0.len(), 2);
    }

    /// New puts an untitled document at the end, in front; the tool in hand
    /// draws in it, with the fill in hand.
    #[test]
    fn new_opens_a_tab_and_the_tool_in_hand_draws_in_it() {
        let _c = crate::ffi_instr::test_lock::lock();
        let e = E::empty_engine();
        e.open(RED, "/art/red.svg");
        e.act(r#"{"action":"select_tool","params":{"tool":"rect"}}"#);
        e.act(r##"{"action":"set_active_color","params":{"color":"#123456"}}"##);
        let fill = e.engine().with_model(|m| m.default_fill);
        let reply = e.act(r#"{"menu_item":"menu_new"}"#);
        assert_eq!(reply["doc_changed"], true, "{reply}");
        let (names, front) = e.tabs();
        assert!(names.len() == 2 && front == 1 && names[1].starts_with("Untitled-"), "{names:?}");
        assert_eq!(e.engine().with_model(|m| m.default_fill), fill, "the paint in hand came along");
        assert_eq!(e.shapes(), 0);
        e.drag(300.0);
        assert_eq!(e.shapes(), 1, "the Rectangle tool draws in the new document");
        e.press("canvas_tab_0");
        assert_eq!(e.shapes(), 1, "and not in the other");
        e.drag(300.0);
        assert_eq!(e.shapes(), 2, "where it draws after the tab is clicked");
    }

    /// A file that is open comes forward; Windows does not tell capitals apart.
    #[test]
    fn a_file_that_is_open_comes_forward() {
        let _c = crate::ffi_instr::test_lock::lock();
        let e = E::empty_engine();
        e.open(RED, "C:\\art\\red.svg");
        e.act(r#"{"menu_item":"menu_select_all"}"#);
        e.act(r#"{"action":"delete_selection"}"#);
        e.open(BLUE, "C:\\art\\blue.svg");
        assert_eq!(e.open(RED, "c:/Art/RED.svg"), 2, "the same file");
        assert_eq!((e.tabs().1, e.shapes()), (0, 0), "with what was done in it since");
        assert_eq!(e.open(RED, "D:\\art\\red.svg"), 1, "another folder is another file");
        assert!(!same_file("/art/red.svg", "/art/RED.svg"), "elsewhere capitals count");
    }

    /// SAVE WRITES INTO THE FILE OF THE DRAWING IN FRONT. Until 2027-01 the shell
    /// kept one path for the window, the last one saved to: save A, open B, Save
    /// wrote B over A's file.
    #[test]
    fn each_document_keeps_its_own_file() {
        let _c = crate::ffi_instr::test_lock::lock();
        let e = E::empty_engine();
        assert_eq!(e.path(), "");
        e.act(r#"{"menu_item":"menu_new"}"#);
        assert_eq!(e.path(), "", "an untitled one has none, so Save asks");
        assert_eq!(e.saved_to("C:\\art\\a.svg"), 1);
        e.open(BLUE, "C:\\art\\b.svg");
        assert_eq!(e.path(), "C:\\art\\b.svg", "Save after Open goes to the opened file");
        e.press("canvas_tab_0");
        assert_eq!(e.path(), "C:\\art\\a.svg");
        assert_eq!(e.saved_to("C:\\art\\c.svg"), 1, "Save As");
        assert_eq!(e.tabs().0, ["c.svg", "b.svg"]);
        e.press("canvas_tab_1");
        assert_eq!(e.path(), "C:\\art\\b.svg", "the other keeps its own");
        assert_eq!(e.saved_to(""), 0);
    }

    /// APP.md, "Closing": a tab without changes goes at once; the one in front
    /// stays, or its left neighbour comes.
    #[test]
    fn a_closed_tab_leaves_its_neighbour_in_front() {
        let _c = crate::ffi_instr::test_lock::lock();
        let e = E::empty_engine();
        for n in ["a", "b", "c"] { e.open(RED, &format!("/art/{n}.svg")); }
        let close = |i: usize| {
            let reply = e.press(&format!("canvas_tab_close_{i}"));
            assert_eq!((&reply["remove_tab"], &reply["dialog"]), (&Value::from(i), &Value::Null), "{reply}");
            assert_eq!(unsafe { jas_document_close(e.0, i) }, 1);
            e.tabs()
        };
        assert_eq!(close(0), (vec!["b.svg".into(), "c.svg".into()], 1), "one behind: c stays in front");
        assert_eq!(e.path(), "/art/c.svg");
        assert_eq!(close(1), (vec!["b.svg".into()], 0), "the left neighbour");
        assert_eq!(e.path(), "/art/b.svg");
        assert_eq!(close(0), (vec![], -1), "and the last");
        assert_eq!(unsafe { jas_document_is_open(e.0) }, 0);
        assert_eq!(unsafe { jas_document_close(e.0, 0) }, 0);
        e.open(RED, "/art/a.svg"); e.open(RED, "/art/b.svg"); e.press("canvas_tab_0");
        assert_eq!(close(0), (vec!["b.svg".into()], 0), "the first closed: the new first comes");
    }

    /// A tab behind with unsaved changes comes forward and asks. Save hands the
    /// saving to the shell; the tab goes only when it was saved.
    #[test]
    fn a_changed_tab_comes_forward_and_asks() {
        let _c = crate::ffi_instr::test_lock::lock();
        let e = E::empty_engine();
        e.open(RED, "/art/it's red.svg");
        e.act(r#"{"menu_item":"menu_select_all"}"#);
        e.act(r#"{"action":"delete_selection"}"#);
        e.open(BLUE, "/art/blue.svg");
        let reply = e.press("canvas_tab_close_0");
        assert_eq!((&reply["dialog"], &reply["remove_tab"]), (&"save_changes_tab".into(), &Value::Null), "{reply}");
        assert_eq!(e.tabs().1, 0, "it is in front, so the question is about what is seen");
        let press = |id: &str| -> Value {
            let ev = serde_json::json!({"widget": id, "event": "click"}).to_string();
            serde_json::from_str(&take(unsafe { jas_dialog_event(e.0, ev.as_ptr(), ev.len()) })).expect("a reply")
        };
        assert_eq!(press("sct_cancel_btn")["dialog"], Value::Null);
        assert_eq!(e.tabs(), (vec!["it's red.svg *".into(), "blue.svg".into()], 0), "Cancel leaves it in front");
        // Ctrl+W asks for the one in front.
        assert_eq!(e.act(r#"{"key":"w","mods":{"ctrl":true}}"#)["dialog"], "save_changes_tab");
        let reply = press("sct_save_btn");
        assert_eq!((&reply["save_then_close_tab"], &reply["dialog"]), (&true.into(), &Value::Null), "{reply}");
        // The shell's Save was broken off: nothing may be lost.
        let after = e.act(r#"{"action":"close_saved_tab"}"#);
        assert!(after["remove_tab"].is_null(), "not saved, not closed: {after}");
        assert_eq!(e.saved_to("/art/it's red.svg"), 1);
        assert_eq!(e.act(r#"{"action":"close_saved_tab"}"#)["remove_tab"], 0, "saved, so it goes");
        // Discard names the tab asked about.
        e.act(r#"{"menu_item":"menu_undo"}"#);
        e.act(r#"{"key":"w","mods":{"ctrl":true}}"#);
        assert_eq!(press("sct_discard_btn")["remove_tab"], 0);
    }

    /// Quit asks about every document, and Save All's walk finds them all.
    #[test]
    fn quit_and_save_all_count_the_tabs_behind() {
        let _c = crate::ffi_instr::test_lock::lock();
        let e = E::empty_engine();
        for n in ["a", "b", "c"] {
            e.open(RED, &format!("/art/{n}.svg"));
            if n != "b" { e.act(r#"{"menu_item":"menu_select_all"}"#); e.act(r#"{"action":"delete_selection"}"#); }
        }
        e.press("canvas_tab_1");
        assert_eq!(e.act(r#"{"menu_item":"menu_quit"}"#)["dialog"], "save_changes_window", "the one in front is saved, two are not");
        unsafe { jas_dialog_dismiss(e.0) };
        let mut saved = vec![];
        while unsafe { jas_document_show_modified(e.0) } == 1 {
            saved.push(e.path());
            assert!(saved.len() < 5, "the walk ends");
            e.saved_to(&e.path());
        }
        assert_eq!(saved, ["/art/a.svg", "/art/c.svg"]);
        assert_eq!(e.act(r#"{"menu_item":"menu_quit"}"#)["close_window"], true, "nothing is left to ask");
    }

    /// A tool's options and the rows chosen in the Layers panel are the
    /// document's; the panels' other state is the window's.
    #[test]
    fn tool_options_and_chosen_rows_are_each_documents_own() {
        let _c = crate::ffi_instr::test_lock::lock();
        let e = E::empty_engine();
        e.open(RED, "/art/a.svg");
        // Seed the panels' scopes.
        e.act(r#"{"menu_item":"menu_select_all"}"#);
        {
            let mut s = e.engine().store.borrow_mut();
            s.set("paintbrush_fidelity", 5.into());
            s.set_panel("layers_panel_content", "collapsed_paths", serde_json::json!([[0]]));
            s.set_panel("layers_panel_content", "search_query", "x".into());
        }
        let read = || { let s = e.engine().store.borrow();
            (s.get("paintbrush_fidelity").clone(), s.get_panel("layers_panel_content", "collapsed_paths").clone(),
             s.get_panel("layers_panel_content", "search_query").clone()) };
        let plain = Workspace::load().unwrap().state_defaults()["paintbrush_fidelity"].clone();
        assert_ne!(plain, Value::from(5), "CONTROL");
        e.open(BLUE, "/art/b.svg");
        assert_eq!(read(), (plain, serde_json::json!([]), "x".into()));
        e.press("canvas_tab_0");
        assert_eq!(read(), (5.into(), serde_json::json!([[0]]), "x".into()));
    }

    /// A text begun in one tab is there when the tab comes back.
    #[test]
    fn a_begun_gesture_waits_in_its_tab() {
        let _c = crate::ffi_instr::test_lock::lock();
        use crate::ffi_pointer::{jas_pointer_event, KIND_PRESS, KIND_RELEASE};
        let e = E::empty_engine();
        e.open(RED, "/art/a.svg"); e.open(BLUE, "/art/b.svg");
        e.act(r#"{"action":"select_tool","params":{"tool":"type"}}"#);
        for k in [KIND_PRESS, KIND_RELEASE] { unsafe { jas_pointer_event(e.0, k, 300.0, 300.0, 0) }; }
        for c in ["h", "i"] { e.act(&format!(r#"{{"key":"{c}"}}"#)); }
        let editing = || e.engine().tool_slot().as_ref().is_some_and(|(_, t)| t.is_editing());
        assert!(editing(), "CONTROL: a text is being typed");
        e.press("canvas_tab_0");
        assert!(!editing(), "the other document has none");
        e.press("canvas_tab_1");
        assert!(editing(), "and here it goes on");
    }

    /// Whether Revert can be chosen hangs on the document's file, not on its
    /// name: the name that Save suggests for a new one begins with `Untitled-`.
    #[test]
    fn a_file_called_untitled_is_a_file() {
        let _c = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        let has_file = || {
            let s = take(unsafe { jas_menu_state(e.0, std::ptr::null(), 0) });
            let rows: Value = serde_json::from_str(&s).unwrap();
            rows.as_array().unwrap().iter().find(|r| r["action"] == "revert").unwrap()["enabled"].clone()
        };
        e.act(r#"{"action":"select_tool","params":{"tool":"rect"}}"#);
        e.drag(100.0);
        assert_eq!((e.shapes(), has_file()), (1, false.into()), "a new drawing has no file");
        assert_eq!(e.saved_to("C:\\art\\Untitled-1.svg"), 1);
        e.drag(200.0);
        assert_eq!(has_file(), true);
        assert_eq!(e.saved_to("C:\\art\\"), 0, "a folder is no file");
        assert_eq!(e.path(), "C:\\art\\Untitled-1.svg");
    }

    #[test]
    fn a_text_that_is_no_drawing_is_refused_with_its_reason() {
        let _c = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        let why = || take(unsafe { jas_last_error_json(e.0) });
        assert_eq!((e.open("no drawing", "/art/a.svg"), e.tabs().0.len()), (0, 1));
        assert!(why().contains("NotADrawing") && why().contains("/art/a.svg"), "{}", why());
        assert_eq!(e.open(RED, "/art/a.svg"), 1);
        assert_eq!(why(), "", "the reason is gone with the next file that opens");
    }

    /// What jas could not keep of a file is said once over its tab, and a file
    /// that is no drawing is named (APP.md, "Open").
    #[test]
    fn a_file_says_what_was_left_out_of_it() {
        let _c = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        let said = || take(unsafe { jas_dialog_plan(e.0, 1600, 900) });
        const NONE: &str = r#"{"open":false}"#;
        const PICTURE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg"><image href="a.png" width="9" height="9"/><rect width="9" height="9"/></svg>"##;
        assert_eq!((e.open(RED, "/art/red.svg"), said().as_str()), (1, NONE));
        assert_eq!(e.open(PICTURE, "/art/picture.svg"), 1);
        assert!(said().contains("Some Parts Were Left Out") && said().contains("images"), "{}", said());
        assert_eq!(unsafe { jas_dialog_dismiss(e.0) }, 1);
        assert_eq!((e.open(PICTURE, "/art/picture.svg"), said().as_str()), (2, NONE), "it is open already");
        assert_eq!(e.open("no drawing", "/art/a tree.svg"), 0);
        assert!(said().contains("a tree.svg"), "{}", said());
        // A file that is no text at all, a photograph, is refused as well.
        unsafe { jas_dialog_dismiss(e.0) };
        let (photo, path) = (b"\xff\xd8\xff\xe0", "/art/photo.svg");
        assert_eq!(unsafe { jas_document_open(e.0, photo.as_ptr(), photo.len(), path.as_ptr(), path.len()) }, 0);
        assert!(said().contains("photo.svg"), "{}", said());
    }

    /// Ctrl+W is the chord that closes, and no other with a W is.
    #[test]
    fn only_ctrl_w_closes_a_tab() {
        let _c = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        e.act(r#"{"action":"new_document"}"#);
        for more in ["shift", "alt"] {
            e.act(&format!(r#"{{"key":"w","mods":{{"ctrl":true,"{more}":true}}}}"#));
            assert_eq!(e.tabs().0.len(), 2, "{more}");
        }
        assert_eq!(e.act(r#"{"key":"w","mods":{"ctrl":true}}"#)["remove_tab"], 1);
    }

    /// After the last tab closed, a shell's load is a tab again at once.
    #[test]
    fn a_load_after_the_last_tab_is_told_to_the_store() {
        let _c = crate::ffi_instr::test_lock::lock();
        let e = E::new();
        unsafe { jas_document_close(e.0, 0) };
        assert!(e.engine().open_svg(RED));
        let of = |k: &str| e.engine().with_store_mut(|s| s.get(k).as_f64());
        assert_eq!((of("tab_count"), of("active_tab")), (Some(1.0), Some(0.0)));
    }
}
