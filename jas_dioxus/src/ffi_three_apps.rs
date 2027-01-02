//! Windows' part of the check that keeps the three apps together
//! (`docs/THREE_APPS.md`): every menu command, shortcut, panel
//! and dialog of the shared file is used through the doors the shell uses, and
//! something that a person sees, or is handed, must change.

use serde_json::{json, Value};

use crate::ffi::*;
use crate::ffi_pointer::*;

/// What the shell does itself, and how it draws: its own source, since no test
/// of this crate runs it.
const WINDOW: &str = include_str!("../../prototypes/sb_winui/MainWindow.xaml.cs");
const PANE: &str = include_str!("../../prototypes/sb_winui/PaneView.cs");
const START: &str = include_str!(concat!("../../test_fixtures/", "three_apps/start.svg"));
const BEFORE: &str = include_str!(concat!("../../test_fixtures/", "three_apps/before.json"));
const GAPS: &str = include_str!(concat!("../../test_fixtures/", "three_apps/known_gaps.json"));

fn take(b: JasBytes) -> String {
    if b.ptr.is_null() { return String::new(); }
    let s = unsafe { std::slice::from_raw_parts(b.ptr, b.len) }.to_vec();
    unsafe { jas_free(b) };
    String::from_utf8(s).unwrap()
}

fn rows(b: JasBytes) -> Value { serde_json::from_str(&take(b)).unwrap_or(Value::Null) }

/// The strings of the `case "…":` lines between two marks of a source.
fn cases<'a>(source: &'a str, from: &str, to: &str) -> Vec<&'a str> {
    let body = source.split_once(from).unwrap_or_else(|| panic!("{from} is gone")).1;
    let body = body.split_once(to).unwrap_or_else(|| panic!("{to} is gone")).0;
    body.lines().filter_map(|l| l.trim().strip_prefix("case \"")?.strip_suffix("\":")).collect()
}

/// Each command of the menus: its item and its action.
fn commands(items: &Value, out: &mut Vec<(String, String)>) {
    for i in items.as_array().into_iter().flatten() {
        if let (Some(id), Some(action)) = (i["id"].as_str(), i["action"].as_str()) { out.push((id.into(), action.into())); }
        commands(&i["items"], out);
    }
}

struct App {
    engine: *mut JasEngine,
    items: Vec<(String, String)>,
    shell_runs: Vec<&'static str>,
    clipboard: String,
    /// What the engine or the menu gave the shell to do.
    handed: Vec<String>,
}
impl Drop for App { fn drop(&mut self) { unsafe { jas_engine_free(self.engine) } } }

impl App {
    /// The start drawing, opened as a file, its round shape clicked.
    fn new(ws: &Value) -> App {
        let engine = jas_engine_new();
        let mut items = vec![];
        commands(&ws["menubar"], &mut items);
        let shell_runs = cases(WINDOW, "private void Invoke(string action", "default:");
        let (layout, path) = ("Default", "/art/start.svg");
        unsafe {
            assert!(!take(jas_layout_load(engine, layout.as_ptr(), layout.len())).is_empty());
            jas_set_viewport_size(engine, 800.0, 600.0);
            assert_eq!(jas_document_open(engine, START.as_ptr(), START.len(), path.as_ptr(), path.len()), 1);
            jas_set_tool(engine, selectable_index("selection").unwrap());
            jas_dialog_dismiss(engine);
        }
        // Its middle is at 150 pt, which the file states as 200 px.
        let (x, y) = unsafe { &*engine }.with_model(|m| (150.0 * m.zoom_level + m.view_offset_x, 150.0 * m.zoom_level + m.view_offset_y));
        unsafe {
            jas_pointer_event(engine, 0, x, y, 0);
            jas_pointer_event(engine, 2, x, y, 0);
            assert_eq!(jas_selection_len(engine), 1, "the click takes the round shape");
        }
        App { engine, items, shell_runs, clipboard: String::new(), handed: vec![] }
    }

    fn ask(&mut self, mut req: Value) -> Value {
        loop {
            let s = req.to_string();
            let reply: Value = serde_json::from_str(&take(unsafe { jas_dispatch_action(self.engine, s.as_ptr(), s.len()) })).unwrap_or(Value::Null);
            let said: Value = serde_json::from_str(&take(unsafe { jas_last_error_json(self.engine) })).unwrap_or(Value::Null);
            // The shell reads the clipboard and asks again.
            if said["panel_event"] == "NeedsClipboard" && req["clipboard"].is_null() {
                req["clipboard"] = json!(self.clipboard);
                continue;
            }
            if let Some(text) = reply["clipboard_write"].as_str() { self.clipboard = text.into(); }
            for what in ["clipboard_write", "export_pdf"] {
                if let Some(text) = reply[what].as_str() { self.handed.push(format!("{what} {text}")); }
            }
            return said;
        }
    }

    /// The workspace's Save As, its name typed and Save pressed.
    fn save_workspace(&mut self) {
        self.item("menu_ws_save_as");
        for ev in [json!({"widget": "ws_name_input", "event": "commit", "value": "Mine"}), json!({"widget": "ws_save", "event": "click"})] {
            let s = ev.to_string();
            take(unsafe { jas_dialog_event(self.engine, s.as_ptr(), s.len()) });
        }
    }

    /// A press on a line of the menu, which takes one that is there and not grey.
    fn item(&mut self, id: &str) {
        let (lines, now): (Value, Value) = (rows(jas_menu_structure()), rows(unsafe { jas_menu_state(self.engine, "{}".as_ptr(), 2) }));
        let Some(line) = lines.as_array().unwrap().iter().find(|r| r["id"] == *id) else { return };
        if !now.as_array().unwrap().iter().any(|r| r["path"] == line["path"] && r["enabled"] == true) { return; }
        let action = &self.items.iter().find(|(i, _)| i == id).expect("an item of the shared file").1;
        if let Some(run) = self.shell_runs.iter().find(|r| *r == action) { self.handed.push(run.to_string()); return; }
        self.ask(json!({"menu_item": id}));
    }

    fn key(&mut self, chord: &str) {
        let (mut name, mut mods) = (chord, json!({}));
        while let Some((word, rest)) = name.split_once('+').filter(|(w, _)| ["Ctrl", "Alt", "Shift"].contains(w)) {
            mods[word.to_lowercase()] = json!(true);
            name = rest;
        }
        let key = if name.len() == 1 && mods["shift"].is_null() { name.to_lowercase() } else { name.to_string() };
        // A chord that the engine names a menu command for goes the menu's way.
        let said = self.ask(json!({"key": key, "mods": mods}));
        let Some(action) = said["menu_action"].as_str() else { return };
        let Some(id) = self.items.iter().find(|(_, a)| a == action).map(|(i, _)| i.clone()) else { return };
        self.item(&id);
    }

    fn sight(&self) -> Vec<String> {
        let mut len = 0usize;
        let cursor = unsafe { jas_canvas_cursor(self.engine, &mut len) };
        let cursor = if cursor.is_null() { &[][..] } else { unsafe { std::slice::from_raw_parts(cursor, len) } };
        let engine = unsafe { &*self.engine };
        vec![
            take(unsafe { jas_document_json(self.engine) }),
            take(unsafe { jas_document_svg(self.engine) }),
            take(unsafe { jas_layout_state(self.engine) }),
            take(unsafe { jas_dialog_plan(self.engine, 400, 0) }),
            format!("{:?}", engine.with_model(|m| (m.zoom_level, m.view_offset_x, m.view_offset_y))),
            format!("{cursor:?}"),
            engine.with_store_mut(|s| s.eval_context()["state"].to_string()),
            self.handed.join("\n"),
        ]
    }
}

/// The leaves of a plan that the shell has no control for, and an empty plan.
fn undrawn(plan: &Value) -> Option<String> {
    let drawn = cases(PANE, "switch (leaf.Type)", "default:");
    let leaves = plan["leaves"].as_array().filter(|l| !l.is_empty());
    let Some(leaves) = leaves else { return Some("nothing is drawn".into()) };
    leaves.iter().filter_map(|l| l["type"].as_str()).find(|k| !drawn.contains(k)).map(|k| format!("no control for a `{k}`"))
}

type Lack = (&'static str, String, String);

/// What Windows lacks of a shared file's entries, and why.
fn lacks(ws: &Value) -> Vec<Lack> {
    let before: Value = serde_json::from_str(BEFORE).unwrap();
    let mut items = vec![];
    commands(&ws["menubar"], &mut items);
    let mut lacks = vec![];
    let run = |app: &mut App, entry: &str| match entry {
        "save workspace" => app.save_workspace(),
        _ if entry.starts_with("menu_") => app.item(entry),
        _ => app.key(entry),
    };
    let entries = items.iter().map(|(id, _)| ("menu", id.as_str(), id.as_str()))
        .chain(ws["shortcuts"].as_array().unwrap().iter().map(|s| {
            let chord = s["key"].as_str().unwrap();
            // A chord of a menu command needs beforehand what the command needs.
            let same = items.iter().find(|(_, a)| s["action"] == **a).map_or(chord, |(i, _)| i);
            ("key", chord, same)
        }));
    for (kind, id, same) in entries {
        let mut app = App::new(ws);
        for first in before[same].as_array().into_iter().flatten() { run(&mut app, first.as_str().unwrap()); }
        // Any request at all makes the engine take up the selection's colours, so
        // one that nobody answers goes first; else a dead command seems to do that.
        app.ask(json!({"action": "nobody_answers_this"}));
        let a = app.sight();
        run(&mut app, id);
        if a == app.sight() { lacks.push((kind, id.to_string(), "nothing changes".to_string())); }
    }
    for id in ws["panels"].as_object().unwrap().keys() {
        let app = App::new(ws);
        let plan = take(unsafe { jas_panel_plan(app.engine, id.as_ptr(), id.len(), 228, 0) });
        if let Some(why) = undrawn(&serde_json::from_str(&plan).unwrap_or(Value::Null)) { lacks.push(("panel", id.clone(), why)); }
    }
    for id in ws["dialogs"].as_object().unwrap().keys() {
        let app = App::new(ws);
        unsafe { jas_dialog_open(app.engine, id.as_ptr(), id.len(), "{}".as_ptr(), 2) };
        let reply: Value = serde_json::from_str(&take(unsafe { jas_dialog_plan(app.engine, 400, 0) })).unwrap_or(Value::Null);
        let why = if reply["id"] == **id { undrawn(&reply["plan"]) } else { Some("it does not open".into()) };
        if let Some(why) = why { lacks.push(("dialog", id.clone(), why)); }
    }
    lacks
}

fn shared() -> Value { serde_json::from_str(include_str!("../../workspace/workspace.json")).unwrap() }

#[test]
fn windows_has_every_entry_of_the_shared_file() {
    let _counters = crate::ffi_instr::test_lock::lock();
    let lacks = lacks(&shared());
    let gaps: Vec<Value> = serde_json::from_str(GAPS).unwrap();
    let known: Vec<(&str, &str)> = gaps.iter().filter(|g| g["app"] == "windows")
        .map(|g| (g["kind"].as_str().unwrap(), g["id"].as_str().unwrap())).collect();
    let new: Vec<_> = lacks.iter().filter(|(k, i, _)| !known.contains(&(k, i))).collect();
    let closed: Vec<_> = known.iter().filter(|(k, i)| !lacks.iter().any(|(a, b, _)| a == k && b == i)).collect();
    assert!(new.is_empty() && closed.is_empty(),
        "Windows lacks these entries of the shared file, and known_gaps.json has no row for them:\n{new:#?}\nrows whose gap is closed:\n{closed:#?}");
}

/// An entry of each kind that the app knows nothing of is told.
#[test]
fn a_planted_gap_is_told() {
    let _counters = crate::ffi_instr::test_lock::lock();
    let mut ws = shared();
    ws["menubar"] = json!([{"items": [{"id": "menu_planted", "action": "planted"}]}]);
    ws["shortcuts"] = json!([{"key": "Ctrl+Alt+J", "action": "planted"}]);
    ws["panels"] = json!({"planted_panel_content": {}});
    ws["dialogs"] = json!({"planted": {}});
    let told: Vec<_> = lacks(&ws).into_iter().map(|(kind, id, _)| format!("{kind} {id}")).collect();
    assert_eq!(told, ["menu menu_planted", "key Ctrl+Alt+J", "panel planted_panel_content", "dialog planted"]);
}

/// A row of the known gaps names an app, an entry that the shared file has, and why.
#[test]
fn each_known_gap_names_an_entry_and_a_reason() {
    let ws = shared();
    let mut items = vec![];
    commands(&ws["menubar"], &mut items);
    for row in serde_json::from_str::<Vec<Value>>(GAPS).unwrap() {
        let [app, kind, id, reason] = ["app", "kind", "id", "reason"].map(|k| row[k].as_str().unwrap_or(""));
        let is = match kind {
            "menu" => items.iter().any(|(i, _)| i == id),
            "key" => ws["shortcuts"].as_array().unwrap().iter().any(|s| s["key"] == *id),
            "panel" => ws["panels"].get(id).is_some(),
            "dialog" => ws["dialogs"].get(id).is_some(),
            _ => false,
        };
        assert!(is && ["web", "mac", "windows"].contains(&app) && reason.len() > 10, "{row}");
    }
}
