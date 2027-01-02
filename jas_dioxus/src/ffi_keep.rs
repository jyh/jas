//! What the app keeps between two starts, in a folder the shell names, and the
//! Window menu's submenus (WORKSPACE.md, "Saved workspaces"; APP.md, "What is
//! kept between visits").
//!
//! The rules are `workspace::kept` and `workspace::session`, which the web runs
//! over the page's storage; here they run over a folder. An engine that was given
//! no folder keeps all in memory: its saved workspaces last as long as it does.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::document::model::Model;
use crate::ffi::{JasBytes, JasEngine};
use crate::interpreter::{menu_state, preferences, workspace::Workspace};
use crate::workspace::kept::{self, Shelf};
use crate::workspace::session;
use crate::workspace::workspace::{AppConfig, WorkspaceLayout};

const PREFERENCES_KEY: &str = "jas_preference_overrides";
const WORKSPACES: &str = "menu_workspace";
const APPEARANCES: &str = "menu_appearance";

/// The two options of the Boolean panel, which an arrangement carries.
const REDUNDANT: &str = "boolean_remove_redundant_points";
const UNPAINTED: &str = "boolean_divide_remove_unpainted";

enum Place { Memory(RefCell<HashMap<String, String>>), Folder(PathBuf) }

/// The file a name is kept in. A workspace's name is what a person typed, and
/// Windows tells no capitals apart and forbids some signs: all but small
/// letters, digits and `_` are written by number.
fn file_of(dir: &Path, key: &str) -> PathBuf {
    let mut name = String::new();
    for b in key.bytes() {
        if b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' { name.push(b as char); }
        else { name.push_str(&format!("%{b:02x}")); }
    }
    // No file system takes a longer name than 255: the rest is a number of it.
    if name.len() > 200 {
        let all = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        name.truncate(180);
        name.push_str(&format!("-{all:016x}"));
    }
    dir.join(name + ".txt")
}

impl Shelf for Place {
    fn get(&self, key: &str) -> Option<String> {
        match self {
            Place::Memory(m) => m.borrow().get(key).cloned(),
            Place::Folder(dir) => std::fs::read_to_string(file_of(dir, key)).ok(),
        }
    }
    /// A file is written beside the old one and then takes its place, so a crash
    /// in the middle leaves the old one whole.
    fn set(&self, key: &str, text: &str) -> bool {
        match self {
            Place::Memory(m) => { m.borrow_mut().insert(key.into(), text.into()); true }
            Place::Folder(dir) => {
                if self.get(key).as_deref() == Some(text) { return true; }
                let (file, new) = (file_of(dir, key), file_of(dir, key).with_extension("new"));
                let done = std::fs::write(&new, text).is_ok() && std::fs::rename(&new, &file).is_ok();
                if !done { let _ = std::fs::remove_file(&new); }
                done
            }
        }
    }
    fn remove(&self, key: &str) {
        match self {
            Place::Memory(m) => { m.borrow_mut().remove(key); }
            Place::Folder(dir) => { let _ = std::fs::remove_file(file_of(dir, key)); }
        }
    }
}

/// What an engine keeps, and where.
pub(crate) struct Keep { place: Place, config: AppConfig }

impl Default for Keep {
    fn default() -> Keep { Keep { place: Place::Memory(RefCell::default()), config: AppConfig::default() } }
}

impl JasEngine {
    /// The rows of each submenu that the menu file leaves to the app, by its id:
    /// they stand before the lines that the file itself puts there. A shell draws
    /// them as they come and sends the row's number back.
    pub(crate) fn submenu_rows(&self) -> Value {
        let config = &self.keep.borrow().config;
        let mut rows: Vec<Value> = menu_state::workspace_entries(&config.saved_layouts, &config.active_layout)
            .as_array().into_iter().flatten()
            .map(|e| json!({"kind": "item", "label": e["label"], "checked": e["checked"], "enabled": true})).collect();
        if !rows.is_empty() { rows.push(json!({"kind": "separator"})); }
        let looks = Workspace::load().map(|ws| ws.appearances()).unwrap_or_default();
        let looks: Vec<Value> = menu_state::appearance_entries(&looks, self.appearance().as_deref())
            .as_array().into_iter().flatten()
            .map(|e| json!({"kind": "item", "label": e["label"], "checked": e["checked"], "enabled": true})).collect();
        json!({ WORKSPACES: rows, APPEARANCES: looks })
    }

    /// The appearance in use: the arrangement carries it. `None` for an engine
    /// whose shell has loaded no arrangement: the theme's own.
    pub(crate) fn appearance(&self) -> Option<String> {
        self.layout.borrow().as_ref().map(|l| l.appearance.clone())
    }

    /// A line of the Window menu that the menu itself does (WORKSPACE.md: called
    /// as actions, these do nothing): row `row` of the submenu `id`, or the item
    /// `id`. `None` for any other; else whether the arrangement is another now.
    pub(crate) fn choose_menu_row(&self, id: &str, row: Option<u64>) -> Option<bool> {
        if !matches!((id, row), (WORKSPACES | APPEARANCES, Some(_)) | ("menu_ws_reset" | "menu_ws_revert" | "menu_tile", None)) { return None; }
        let mut held = self.layout.borrow_mut();
        let Some(layout) = held.as_mut() else { return Some(false) };
        let Keep { place, config } = &mut *self.keep.borrow_mut();
        let done = match (id, row) {
            ("menu_tile", _) => { kept::tile(layout); true }
            ("menu_ws_reset", _) => { kept::reset(place, config, layout); true }
            ("menu_ws_revert", _) => kept::revert(place, config, layout),
            (APPEARANCES, Some(row)) => match Workspace::load().and_then(|ws| ws.appearances().into_iter().nth(row as usize)) {
                Some((name, _)) => { layout.appearance = name; layout.bump(); true }
                None => false,
            },
            (_, row) => match row.and_then(|r| kept::saved_names(config).into_iter().nth(r as usize)) {
                Some(name) => { kept::switch(place, config, layout, &name); true }
                None => false,
            },
        };
        layout.ensure_pane_layout(crate::ffi::ENGINE_PANE_VIEWPORT.0, crate::ffi::ENGINE_PANE_VIEWPORT.1);
        self.take_options(layout);
        Some(done)
    }

    /// The dialog's Save (`save_layout`): the arrangement under `name`.
    pub(crate) fn save_workspace(&self, name: &str) {
        let Keep { place, config } = &mut *self.keep.borrow_mut();
        if let Some(layout) = self.layout.borrow().as_ref() { kept::save_as(place, config, layout, name); }
    }

    /// The `workspace.*` facts that the menus and the dialogs read.
    pub(crate) fn workspace_names(&self) -> Value {
        let config = &self.keep.borrow().config;
        let saved = kept::has_saved_layout(config);
        json!({"has_saved_layout": saved, "active_layout_name": if saved { &config.active_layout } else { "" },
               "saved_layouts": kept::saved_names(config)})
    }

    /// After an act: what it changed of the arrangement and the preferences is
    /// stored at once.
    pub(crate) fn keep_arrangement(&self) {
        let keep = self.keep.borrow();
        if let Some(layout) = self.layout.borrow_mut().as_mut() {
            let store = self.store.borrow();
            let flag = |key: &str, was: bool| store.get(key).as_bool().unwrap_or(was);
            let was = &mut layout.boolean_options;
            let now = (flag(REDUNDANT, was.remove_redundant_points), flag(UNPAINTED, was.divide_remove_unpainted));
            if now != (was.remove_redundant_points, was.divide_remove_unpainted) {
                (was.remove_redundant_points, was.divide_remove_unpainted) = now;
                layout.bump();
            }
            if layout.needs_save() {
                kept::store_working_copy(&keep.place, layout);
                layout.mark_saved();
            }
        }
        if let Place::Folder(_) = keep.place {
            let now = preferences::overrides_json();
            if now != "{}" || keep.place.get(PREFERENCES_KEY).is_some() { keep.place.set(PREFERENCES_KEY, &now); }
        }
    }

    /// The Boolean panel's options are those of the arrangement that came in.
    fn take_options(&self, layout: &WorkspaceLayout) {
        let mut store = self.store.borrow_mut();
        store.set(REDUNDANT, layout.boolean_options.remove_redundant_points.into());
        store.set(UNPAINTED, layout.boolean_options.divide_remove_unpainted.into());
    }

    /// Store every open drawing, saved or not.
    fn keep_documents(&self) {
        let keep = self.keep.borrow();
        self.with_open_tabs(|tabs, front| session::save_session(&keep.place, tabs, front));
    }

    /// Keep everything in `dir` from here on, and take up what is there.
    fn keep_in(&self, dir: &Path) -> bool {
        if std::fs::create_dir_all(dir).is_err() { return false; }
        let place = Place::Folder(dir.to_path_buf());
        if let Some(json) = place.get(PREFERENCES_KEY) {
            preferences::load_overrides_json(&json);
            // Read from them at a start (state.yaml).
            let plain = Workspace::load().map(|ws| ws.state_defaults());
            if let Some(open) = plain.and_then(|d| d.get("brushes_open_libraries").cloned()) {
                self.store.borrow_mut().set("brushes_open_libraries", open);
            }
        }
        let config = kept::load_config(&place);
        let mut layout: WorkspaceLayout = kept::start(&place, &config);
        layout.ensure_pane_layout(crate::ffi::ENGINE_PANE_VIEWPORT.0, crate::ffi::ENGINE_PANE_VIEWPORT.1);
        layout.mark_saved();
        self.take_options(&layout);
        *self.layout.borrow_mut() = Some(layout);
        let session = session::load_session(&place);
        *self.keep.borrow_mut() = Keep { place, config };
        // With nothing kept from before there is no document (APP.md, "The page at its start").
        let (front, tabs) = session.unwrap_or_default();
        self.take_up(front, tabs);
        true
    }

    /// The drawings of the last session in place of the one an engine starts with.
    fn take_up(&self, front: usize, tabs: Vec<session::RestoredTab>) {
        self.forget_the_first_document();
        crate::document::model::advance_next_untitled_past(&tabs.iter().map(|t| t.filename.clone()).collect::<Vec<_>>());
        self.write_tab_state();
        for t in tabs {
            let mut model = Model::new(t.document, Some(t.filename));
            if t.modified { model.mark_unsaved(); }
            self.add_tab(model, None, t.path);
        }
        self.show_tab(front);
    }
}

/// **Keep the arrangement, the preferences and the open drawings in the folder
/// `dir`**, and take up what an earlier start left there: the engine then holds
/// that arrangement ([`crate::ffi::jas_layout_state`]), its saved workspaces and
/// its drawings in their tabs, unsaved ones still marked. To be called once,
/// before anything is opened. The arrangement and the preferences are stored by
/// the act that changes them, the drawings by [`jas_keep_documents`]. 1 when the
/// folder is there or could be made, 0 and nothing changed when not, 255 for a
/// null engine.
///
/// # Safety
/// `e` must be NULL or live; `dir` NULL or valid for `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jas_keep_in(e: *mut JasEngine, dir: *const u8, len: usize) -> u8 {
    let Some(engine) = (unsafe { e.as_ref() }) else { return 255 };
    let Ok(dir) = (unsafe { crate::ffi::utf8(dir, len) }) else { return 0 };
    u8::from(!dir.is_empty() && engine.keep_in(Path::new(dir)))
}

/// **Store the open drawings** where [`jas_keep_in`] said, saved or not: every 30
/// seconds and when the window closes, as the web page does. With none open the
/// stored ones are taken away. On a full or forbidden disk nothing is said: what
/// then comes back is in APP.md, "What is kept between visits".
///
/// # Safety
/// `e` must be NULL or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jas_keep_documents(e: *mut JasEngine) {
    if let Some(engine) = unsafe { e.as_ref() } { engine.keep_documents(); }
}

/// **The rows of the submenus** that the menu structure marks `dynamic`, which
/// stand before the lines the structure itself gives them:
/// `{"<submenu id>": [{"kind": "item", "label", "checked", "enabled"} |
/// {"kind": "separator"}]}`. A chosen row goes back as `{"menu_item": "<submenu
/// id>", "row": <its number, from 0, separators counted>}` by
/// [`crate::ffi::jas_dispatch_action`]. A submenu not named here has no rows yet.
/// **BL4**: copy the span, then release with [`crate::ffi::jas_free`].
///
/// # Safety
/// `e` must be NULL or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jas_menu_rows(e: *mut JasEngine) -> JasBytes {
    let Some(engine) = (unsafe { e.as_ref() }) else { return JasBytes::empty() };
    JasBytes::from_string(engine.submenu_rows().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::*;
    use crate::ffi_instr::test_lock;

    const RED: &str = r##"<svg xmlns="http://www.w3.org/2000/svg"><rect x="5" y="5" width="20" height="20" fill="#ff0000"/></svg>"##;

    /// A folder of a test's own, gone after it.
    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Dir {
            let dir = std::env::temp_dir().join(format!("jas-keep-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            Dir(dir)
        }
    }
    impl Drop for Dir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); preferences::load_overrides_json("{}"); } }

    struct E(*mut JasEngine);
    impl Drop for E { fn drop(&mut self) { unsafe { jas_engine_free(self.0) } } }
    fn take(b: JasBytes) -> String {
        if b.ptr.is_null() { return String::new(); }
        let s = unsafe { std::slice::from_raw_parts(b.ptr, b.len) }.to_vec();
        unsafe { jas_free(b) };
        String::from_utf8(s).unwrap()
    }
    fn json_of(s: &str) -> Value { serde_json::from_str(s).unwrap_or(Value::Null) }
    impl E {
        /// An engine as the shell starts it.
        fn start(dir: &Dir) -> E {
            let e = E(jas_engine_new());
            let path = dir.0.to_str().unwrap();
            assert_eq!(unsafe { jas_keep_in(e.0, path.as_ptr(), path.len()) }, 1);
            e
        }
        fn act(&self, req: Value) -> Value {
            let req = req.to_string();
            json_of(&take(unsafe { jas_dispatch_action(self.0, req.as_ptr(), req.len()) }))
        }
        fn item(&self, id: &str) -> Value { self.act(json!({"menu_item": id})) }
        fn choose(&self, label: &str) -> Value {
            let rows = json_of(&take(unsafe { jas_menu_rows(self.0) }));
            let at = rows[WORKSPACES].as_array().unwrap().iter().position(|r| r["label"] == label).expect(label);
            self.act(json!({"menu_item": WORKSPACES, "row": at}))
        }
        /// The rows of the Workspace submenu, a check mark as `*`.
        fn rows(&self) -> Vec<String> {
            json_of(&take(unsafe { jas_menu_rows(self.0) }))[WORKSPACES].as_array().unwrap().iter().map(|r| {
                if r["kind"] == "separator" { return "-".into(); }
                format!("{}{}", if r["checked"] == true { "*" } else { "" }, r["label"].as_str().unwrap())
            }).collect()
        }
        fn checked(&self, id: &str) -> Value {
            let at = json_of(&take(jas_menu_structure())).as_array().unwrap().iter()
                .find(|n| n["id"] == id).expect(id)["path"].clone();
            json_of(&take(unsafe { jas_menu_state(self.0, std::ptr::null(), 0) })).as_array().unwrap().iter()
                .find(|n| n["path"] == at).unwrap()["checked"].clone()
        }
        fn option(&self, key: &str) -> Value { unsafe { self.0.as_ref() }.unwrap().store.borrow().get(key).clone() }
        fn set_option(&self, key: &str, on: bool) {
            let engine = unsafe { self.0.as_ref() }.unwrap();
            engine.store.borrow_mut().set(key, on.into());
            engine.keep_arrangement();
        }
        fn layout(&self) -> Value { json_of(&take(unsafe { jas_layout_state(self.0) })) }
        fn save_as(&self, name: &str) -> Value {
            assert_eq!(self.item("menu_ws_save_as")["dialog"], "workspace_save_as");
            let plan = json_of(&take(unsafe { jas_dialog_plan(self.0, 1600, 900) }))["plan"].clone();
            assert!(plan.is_object(), "the dialog is drawn");
            for ev in [json!({"widget": "ws_name_input", "event": "commit", "value": name}), Value::Null] {
                let ev = if ev.is_null() { json!({"path": button(&plan, "Save"), "event": "click"}) } else { ev };
                let ev = ev.to_string();
                let reply = json_of(&take(unsafe { jas_dialog_event(self.0, ev.as_ptr(), ev.len()) }));
                if reply["dialog"].is_null() { return reply; }
            }
            json!("still open")
        }
        fn tabs(&self) -> (Vec<String>, i64) {
            let o = unsafe { self.0.as_ref() }.unwrap().open_documents();
            (o.documents.into_iter().map(|(n, m)| if m { format!("{n} *") } else { n }).collect(), o.front)
        }
    }
    /// The path of the button that reads `label`.
    fn button(plan: &Value, label: &str) -> Value {
        ["chrome", "containers", "leaves"].iter().flat_map(|k| plan[*k].as_array().into_iter().flatten())
            .find(|x| x["type"] == "button" && x["static"]["label"] == label)
            .unwrap_or_else(|| panic!("{label}: {plan}"))["path"].clone()
    }

    /// Window > Appearance: the three in their order, the one in use ticked; the
    /// shell gets its colours, the ground under the page follows, a start later it
    /// is still there, and Reset brings the dark one back (WORKSPACE.md).
    #[test]
    fn an_appearance_is_chosen_from_the_menu_and_kept() {
        let _counters = test_lock::lock();
        let dir = Dir::new("appearance");
        let looks = |e: &E| -> Vec<String> {
            json_of(&take(unsafe { jas_menu_rows(e.0) }))[APPEARANCES].as_array().unwrap().iter()
                .map(|r| format!("{}{}", if r["checked"] == true { "*" } else { "" }, r["label"].as_str().unwrap())).collect()
        };
        let ground = |e: &E| crate::ffi_pointer::pasteboard_color(unsafe { e.0.as_ref() }.unwrap().appearance().as_deref());
        let hex = crate::geometry::element::Color::from_hex;
        {
            let e = E::start(&dir);
            assert_eq!(looks(&e), ["*Dark Gray", "Medium Gray", "Light Gray"]);
            assert_eq!((e.layout()["look"]["dark"].clone(), ground(&e)), (json!(true), hex("#3c3c3c")));
            let reply = e.act(json!({"menu_item": APPEARANCES, "row": 2}));
            assert_eq!(reply["layout"]["look"]["name"], "light_gray");
            assert_eq!(reply["layout"]["look"]["dark"], false);
            assert_eq!(reply["layout"]["look"]["colors"]["text"], "#1d1d1f");
            assert_eq!(reply["doc_changed"], false, "never the drawing");
            assert_eq!(ground(&e), hex("#f0f0f0"));
            assert_eq!(e.act(json!({"menu_item": APPEARANCES, "row": 3})), Value::Null, "there is no fourth");
        }
        let e = E::start(&dir);
        assert_eq!(looks(&e), ["Dark Gray", "Medium Gray", "*Light Gray"]);
        assert_eq!(e.item("menu_ws_reset")["layout"]["look"]["dark"], true);
        assert_eq!(looks(&e)[0], "*Dark Gray");
    }

    /// File > Export to PDF asks the shell to save, under the document's name.
    #[test]
    fn export_to_pdf_names_the_file() {
        let _counters = test_lock::lock();
        let e = E(jas_engine_new());
        let path = "/tmp/a tree.svg";
        assert_eq!(unsafe { jas_document_saved_to(e.0, path.as_ptr(), path.len()) }, 1);
        let reply = e.item("menu_export_pdf");
        assert_eq!((reply["export_pdf"].clone(), reply["doc_changed"].clone()), (json!("a tree.pdf"), json!(false)));
    }

    /// An arrangement carries the two options of the Boolean panel: a workspace
    /// that is chosen brings its own, and the ones before do not overwrite them.
    #[test]
    fn a_workspace_brings_its_boolean_options() {
        let _counters = test_lock::lock();
        let dir = Dir::new("options");
        {
            let e = E::start(&dir);
            assert_eq!(e.option(UNPAINTED), false, "the plain one");
            e.set_option(UNPAINTED, true);
            e.save_as("Cutting");
            e.choose("Default");
            assert_eq!(e.option(UNPAINTED), false);
            e.choose("Cutting");
            assert_eq!(e.option(UNPAINTED), true);
        }
        assert_eq!(E::start(&dir).option(UNPAINTED), true, "and a start later");
    }

    /// The name of a workspace is a file's name here, however long it is.
    #[test]
    fn a_long_name_keeps_its_workspace() {
        let _counters = test_lock::lock();
        let dir = Dir::new("long");
        let place = Place::Folder(dir.0.clone());
        std::fs::create_dir_all(&dir.0).unwrap();
        let (a, b) = ("\u{4e00}".repeat(90), "\u{4e00}".repeat(91));
        place.set(&a, "a");
        place.set(&b, "b");
        assert_eq!((place.get(&a).as_deref(), place.get(&b).as_deref()), (Some("a"), Some("b")));
    }

    /// The Window menu's whole story, and that another start finds it.
    #[test]
    fn the_arrangement_is_kept_and_saved_under_names() {
        let _counters = test_lock::lock();
        let dir = Dir::new("layout");
        {
            let e = E::start(&dir);
            assert_eq!(e.rows(), ["*Default", "-"]);
            assert_eq!((e.checked("menu_color"), e.checked("menu_concepts")), (true.into(), false.into()));
            e.act(json!({"menu_item": "menu_concepts"}));
            assert_eq!(e.checked("menu_concepts"), true, "the check mark follows the panel");
            e.save_as("Söße/1.");
            assert_eq!(e.rows()[..2], ["Default", "*Söße/1."]);
            e.act(json!({"menu_item": "menu_color"}));
            assert_eq!(e.checked("menu_color"), false);
        }
        let e = E::start(&dir);
        assert_eq!((e.checked("menu_concepts"), e.checked("menu_color")), (true.into(), false.into()), "as it was left");
        assert_eq!(e.rows()[..2], ["Default", "*Söße/1."]);
        let back = e.item("menu_ws_revert");
        assert_eq!(back["layout"], e.layout(), "the reply carries the arrangement to draw");
        assert_eq!(e.checked("menu_color"), true);
        e.choose("Default");
        assert_eq!(e.checked("menu_concepts"), false);
        e.choose("Söße/1.");
        assert_eq!(e.checked("menu_concepts"), true);
        e.item("menu_ws_reset");
        assert_eq!(e.checked("menu_concepts"), false);
        assert_eq!(e.rows(), ["Default", "Söße/1.", "-"], "no name is checked");
        assert_eq!(e.item("menu_ws_revert"), Value::Null, "nothing to return to");
    }

    /// Names that Windows would take for one, or for none at all, are apart.
    #[test]
    fn each_name_has_a_file_of_its_own() {
        let _counters = test_lock::lock();
        let dir = Dir::new("names");
        std::fs::create_dir_all(&dir.0).unwrap();
        let place = Place::Folder(dir.0.clone());
        let names = ["jas_layout:a", "jas_layout:A", "jas_layout:a.", "jas_layout:a ", "jas_layout:a/b", "jas_layout:a\\b", "jas_layout:%61"];
        for n in names { place.set(n, n); }
        for n in names { assert_eq!(place.get(n).as_deref(), Some(n)); }
        let files: std::collections::BTreeSet<String> = std::fs::read_dir(&dir.0).unwrap()
            .map(|f| f.unwrap().file_name().to_str().unwrap().to_lowercase()).collect();
        assert_eq!(files.len(), names.len(), "{files:?}");
        place.remove("jas_layout:A");
        assert_eq!((place.get("jas_layout:A"), place.get("jas_layout:a").is_some()), (None, true));
    }

    /// The drawings come back in their tabs, each with its file and its unsaved mark.
    #[test]
    fn the_open_drawings_come_back() {
        let _counters = test_lock::lock();
        let dir = Dir::new("session");
        {
            let e = E::start(&dir);
            let path = r"C:\d\red.svg";
            unsafe { jas_document_open(e.0, RED.as_ptr(), RED.len(), path.as_ptr(), path.len()) };
            e.act(json!({"action": "select_all"}));
            e.act(json!({"action": "delete_selection"}));
            e.act(json!({"action": "new_document"}));
            assert_eq!(e.tabs().0[0], "red.svg *", "the control");
            e.act(json!({"action": "set_active_tab"}));
            unsafe { jas_keep_documents(e.0) };
        }
        let e = E::start(&dir);
        let (names, front) = e.tabs();
        assert_eq!((names[0].as_str(), names.len(), front), ("red.svg *", 2, 1));
        assert!(names[1].starts_with("Untitled-"));
        e.act(json!({"action": "new_document"}));
        assert!(!names.contains(&e.tabs().0[2]), "the next new one has a name of its own");
        unsafe { jas_document_close(e.0, 2) };
        unsafe { e.0.as_ref() }.unwrap().show_tab(0);
        assert_eq!(take(unsafe { jas_document_path(e.0) }), r"C:\d\red.svg", "Save writes into its file");
        unsafe { jas_document_close(e.0, 0) };
        unsafe { jas_document_close(e.0, 0) };
        unsafe { jas_keep_documents(e.0) };
        assert!(E::start(&dir).tabs().0.is_empty(), "with none open nothing comes back");
    }

    /// The first start shows no drawing but the logo, and New makes the first one.
    #[test]
    fn with_nothing_kept_there_is_no_drawing() {
        let _counters = test_lock::lock();
        let e = E::start(&Dir::new("nothing"));
        assert_eq!((e.tabs(), unsafe { jas_document_is_open(e.0) }), ((vec![], -1), 0));
        let logos = || {
            let pane = "canvas_pane";
            let plan = json_of(&take(unsafe { jas_panel_plan(e.0, pane.as_ptr(), pane.len(), 800, 600) }));
            plan["leaves"].as_array().unwrap().iter().filter(|l| l["type"] == "brand_logo")
                .filter(|l| l["display"]["logo.svg"].as_str().is_some_and(|s| s.contains("<svg"))).count()
        };
        assert_eq!(logos(), 1);
        e.item("menu_new");
        assert_eq!((e.tabs().0.len(), e.tabs().1, logos()), (1, 0, 0));
        assert!(e.tabs().0[0].starts_with("Untitled-"));
    }

    /// Tile ends a maximised canvas.
    #[test]
    fn tile_runs_from_the_menu() {
        let _counters = test_lock::lock();
        let e = E::start(&Dir::new("tile"));
        let op = r#"{"op":"toggle_canvas_maximized"}"#;
        take(unsafe { jas_layout_apply(e.0, op.as_ptr(), op.len()) });
        assert_eq!(e.layout()["canvas_maximized"], true, "the control");
        assert_eq!(e.act(json!({"menu_item": "menu_tile"}))["layout"]["canvas_maximized"], false);
    }

    /// The Boolean panel's options go with the arrangement, the preferences beside it.
    #[test]
    fn options_and_preferences_are_kept() {
        let _counters = test_lock::lock();
        let dir = Dir::new("options");
        let read = |e: &E, key: &str| unsafe { e.0.as_ref() }.unwrap().store.borrow().get(key).clone();
        {
            let e = E::start(&dir);
            assert_eq!(read(&e, UNPAINTED), false);
            unsafe { e.0.as_ref() }.unwrap().store.borrow_mut().set(UNPAINTED, true.into());
            preferences::toggle_member("brushes.persistent_libraries", &json!("kept_library"));
            e.act(json!({"action": "select_all"}));
        }
        preferences::load_overrides_json("{}");
        let e = E::start(&dir);
        assert_eq!(read(&e, UNPAINTED), true);
        assert!(read(&e, "brushes_open_libraries").to_string().contains("kept_library"));
    }
}
